import { type FormEvent, useEffect, useState } from 'react';
import { api, type AppError, type FabricLoader, type Instance, toAppError } from '../api';
import { bannerOf, bannerText, parseBanner, suggestBanner } from '../lib/banner';
import { frostLabel, frostWorks, LOADERS, loaderStatus, newInput, toInput, withGame } from '../lib/rules';
import { app, refreshInstances } from '../state';
import { BannerPicker } from '../ui/BannerPicker';
import { Button, Dialog, Field, MemoryControl, Select, Switch } from '../ui/controls';
import { CatalogHint, VersionOptions } from '../ui/install';

interface Props {
	/** Leave out to create a new instance. */
	instance?: Instance;
	onClose: () => void;
	onSaved?: (instance: Instance) => void;
}

const STATE_LABEL = {
	supported: 'Frost ready',
	installable: 'Available',
	planned: 'Planned',
	unavailable: 'Unavailable',
};

export function InstanceEditor({ instance, onClose, onSaved }: Props) {
	const catalog = app.use((state) => state.catalog);
	const settings = app.use((state) => state.settings);
	const [input, setInput] = useState(() =>
		instance ? toInput(instance) : newInput(settings, catalog, bannerText(suggestBanner(app.get().instances))),
	);
	const [error, setError] = useState<AppError | null>(null);
	const [saving, setSaving] = useState(false);

	const change = (part: Partial<typeof input>) => {
		setInput({ ...input, ...part });
		setError(null);
	};
	const errorFor = (field: string) => (error?.field === field ? error.message : null);
	const compatible = frostWorks(catalog, input.minecraft_version, input.loader);

	const fabric = useFabricLoaders(input.loader === 'fabric' ? input.minecraft_version : null);

	const submit = async (event: FormEvent) => {
		event.preventDefault();
		setSaving(true);
		try {
			const saved = instance
				? await api.updateInstance(instance.id, input)
				: await api.createInstance(input);
			await refreshInstances();
			onSaved?.(saved);
			onClose();
		} catch (problem) {
			setError(toAppError(problem));
			setSaving(false);
		}
	};

	const javaFields = ['java_path', 'jvm_args'];
	return (
		<Dialog title={instance ? `Edit ${instance.name}` : 'New instance'} onClose={onClose}>
			<form onSubmit={submit} noValidate>
				<div className="dialog-body">
					<BannerPicker
						banner={parseBanner(input.banner) ?? bannerOf({ id: instance?.id ?? '', banner: null })}
						error={errorFor('banner')}
						onChange={(banner) => change({ banner: bannerText(banner) })}
					/>
					<Field label="Name" error={errorFor('name')}>
						{(ids) => (
							<input
								{...ids}
								type="text"
								className="text"
								autoFocus
								maxLength={48}
								value={input.name}
								onChange={(event) => change({ name: event.target.value })}
							/>
						)}
					</Field>
					<Field label="Minecraft version" error={errorFor('minecraft_version')}>
						{(ids) => (
							<Select
								{...ids}
								value={input.minecraft_version}
								onChange={(event) =>
									change(withGame(input, catalog, { minecraft_version: event.target.value }))
								}
							>
								<VersionOptions current={input.minecraft_version} />
							</Select>
						)}
					</Field>
					<CatalogHint />
					<fieldset className="loaders">
						<legend>Mod loader</legend>
						{LOADERS.map((loader) => {
							const status = loaderStatus(catalog, input.minecraft_version, loader.id);
							return (
								<label key={loader.id} className={status.state}>
									<input
										type="radio"
										name="loader"
										value={loader.id}
										checked={input.loader === loader.id}
										disabled={status.state === 'unavailable'}
										onChange={() => change(withGame(input, catalog, { loader: loader.id }))}
									/>
									<strong>{loader.label}</strong>
									<span>{status.note}</span>
									<em>{STATE_LABEL[status.state]}</em>
								</label>
							);
						})}
						<p className="quiet">
							Frost installs vanilla and Fabric. The others can be set up now and installed in a later
							version.
						</p>
						{errorFor('loader') && (
							<p className="field-error" role="alert">
								{error?.message}
							</p>
						)}
					</fieldset>
					{input.loader === 'fabric' && (
						<Field
							label="Fabric Loader"
							help={
								fabric.failed
									? "The list couldn't be loaded. The best version is chosen when installing."
									: input.frost_integration
										? 'Only versions tested with Frost modules.'
										: 'The best version is right for almost everyone.'
							}
							error={errorFor('loader_version')}
						>
							{(ids) => (
								<Select
									{...ids}
									value={input.loader_version ?? ''}
									onChange={(event) => change({ loader_version: event.target.value || null })}
								>
									<option value="">Best for {input.minecraft_version}</option>
									{loaderChoices(fabric.list, input.loader_version, input.frost_integration).map((loader) => (
										<option key={loader.version} value={loader.version}>
											{loader.version}
											{loader.stable ? '' : ' (beta)'}
										</option>
									))}
								</Select>
							)}
						</Field>
					)}
					<Field
						label={frostLabel(catalog, input.minecraft_version)}
						help={
							catalog.native_versions.includes(input.minecraft_version)
								? "Plays this in Frost's own client. It is early: your own worlds and servers without accounts."
								: compatible
								? 'Adds the Frost mod and Fabric API to this instance.'
								: `Need Fabric on Minecraft ${catalog.frost_version}.`
						}
						error={errorFor('frost_integration')}
					>
						{({ id }) => (
							<Switch
								id={id}
								checked={input.frost_integration}
								disabled={!compatible}
								// A loader version Frost wasn't tested with can't stay chosen.
								onChange={(frost_integration) => change({ frost_integration, loader_version: null })}
							/>
						)}
					</Field>
					<Field label="Memory" error={errorFor('memory_mb')}>
						{({ id }) => (
							<MemoryControl id={id} value={input.memory_mb} onChange={(memory_mb) => change({ memory_mb })} />
						)}
					</Field>
					<details
						open={javaFields.includes(error?.field ?? '') || input.java_path !== null || input.jvm_args !== ''}
					>
						<summary>Java</summary>
						<Field
							label="Java for this instance"
							help={
								input.java_path ??
								'Frost uses your default if it fits, then another one on this PC, and downloads the right one if there is none.'
							}
							error={errorFor('java_path')}
						>
							{({ id }) => (
								<div className="buttons">
									<Button
										id={id}
										onClick={async () => {
											const path = await api.pickJava();
											if (path) change({ java_path: path });
										}}
									>
										Choose Java…
									</Button>
									{input.java_path && (
										<Button look="quiet" onClick={() => change({ java_path: null })}>
											Use default
										</Button>
									)}
								</div>
							)}
						</Field>
						<Field label="Java arguments" help="For experienced users." error={errorFor('jvm_args')}>
							{(ids) => (
								<input
									{...ids}
									type="text"
									className="text code"
									spellCheck={false}
									value={input.jvm_args}
									onChange={(event) => change({ jvm_args: event.target.value })}
								/>
							)}
						</Field>
					</details>
					{error && error.field === null && (
						<p className="field-error" role="alert">
							{error.message}
						</p>
					)}
				</div>
				<footer>
					<Button look="quiet" onClick={onClose}>
						Cancel
					</Button>
					<Button look="primary" type="submit" disabled={saving}>
						{instance ? 'Save changes' : 'Create instance'}
					</Button>
				</footer>
			</form>
		</Dialog>
	);
}

/** The loader versions for a Minecraft version, from Fabric. Null: none needed. */
function useFabricLoaders(version: string | null): { list: FabricLoader[]; failed: boolean } {
	const [state, setState] = useState<{ version: string | null; list: FabricLoader[]; failed: boolean }>({
		version: null,
		list: [],
		failed: false,
	});
	useEffect(() => {
		if (version === null) return;
		let current = true;
		api.fabricLoaders(version).then(
			(list) => current && setState({ version, list, failed: false }),
			() => current && setState({ version, list: [], failed: true }),
		);
		return () => {
			current = false;
		};
	}, [version]);
	// Never offers the versions of another Minecraft version while the new list loads.
	return state.version === version ? state : { list: [], failed: false };
}

/** The versions to offer. The saved one stays listed while the list is missing. */
function loaderChoices(list: FabricLoader[], chosen: string | null, frost: boolean): FabricLoader[] {
	const usable = list.filter((loader) => loader.frost || !frost);
	if (chosen === null || usable.some((loader) => loader.version === chosen)) return usable;
	return [{ version: chosen, stable: true, frost }, ...usable];
}

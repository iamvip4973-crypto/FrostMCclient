import { Image, Shuffle } from 'lucide-react';
import { useId, useState } from 'react';
import { BannerArt } from '../art/BannerArt';
import { type Banner, newSeed, SCENES } from '../lib/banner';
import { Button } from './controls';

interface Props {
	banner: Banner;
	error?: string | null;
	onChange: (banner: Banner) => void;
}

/** The banner of an instance, large, with the other scenes one click away. */
export function BannerPicker({ banner, error, onChange }: Props) {
	const [open, setOpen] = useState(false);
	const id = useId();
	return (
		<div className="banner-picker">
			<div className="banner-preview">
				<BannerArt banner={banner} />
				<div className="buttons">
					<Button onClick={() => onChange({ ...banner, seed: newSeed() })}>
						<Shuffle />
						New landscape
					</Button>
					<Button aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}>
						<Image />
						Change banner
					</Button>
				</div>
			</div>
			{open && (
				<fieldset className="banner-choices" id={id}>
					<legend className="visually-hidden">Banner</legend>
					{SCENES.map((scene) => (
						<label key={scene.id}>
							<input
								type="radio"
								name="banner"
								className="visually-hidden"
								checked={banner.scene === scene.id}
								onChange={() => onChange({ ...banner, scene: scene.id })}
							/>
							<BannerArt banner={{ scene: scene.id, seed: banner.seed }} />
							<span>{scene.label}</span>
						</label>
					))}
				</fieldset>
			)}
			{error && (
				<p className="field-error" role="alert">
					{error}
				</p>
			)}
		</div>
	);
}

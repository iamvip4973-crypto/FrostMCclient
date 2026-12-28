// The small set of controls every page is built from.
import { AnimatePresence, m } from 'motion/react';
import {
	type ButtonHTMLAttributes,
	type ReactNode,
	type SelectHTMLAttributes,
	useEffect,
	useId,
	useRef,
} from 'react';
import { X } from 'lucide-react';
import { Sprite, type SpriteName } from '../art/PixelArt';
import { formatMemory, isRiskyMemory } from '../lib/rules';
import { app, dismissToast, toasts } from '../state';

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
	look?: 'primary' | 'plain' | 'quiet' | 'danger';
}

export function Button({ look = 'plain', className = '', ...props }: ButtonProps) {
	return <button type="button" className={`button ${look} ${className}`} {...props} />;
}

export function Select(props: SelectHTMLAttributes<HTMLSelectElement>) {
	return <select {...props} className={`select ${props.className ?? ''}`} />;
}

interface FieldProps {
	label: string;
	help?: ReactNode;
	error?: string | null;
	/** Receives the ids that connect the control to its label and messages. */
	children: (ids: { id: string; 'aria-describedby': string; 'aria-invalid': boolean }) => ReactNode;
}

export function Field({ label, help, error, children }: FieldProps) {
	const id = useId();
	return (
		<div className="field">
			<div className="field-label">
				<label htmlFor={id}>{label}</label>
				{help && <p>{help}</p>}
			</div>
			<div className="field-control">
				{children({ id, 'aria-describedby': `${id}-error`, 'aria-invalid': Boolean(error) })}
				<p className="field-error" id={`${id}-error`} role={error ? 'alert' : undefined}>
					{error}
				</p>
			</div>
		</div>
	);
}

interface SwitchProps {
	id?: string;
	checked: boolean;
	disabled?: boolean;
	label?: string;
	onChange: (checked: boolean) => void;
}

export function Switch({ id, checked, disabled, label, onChange }: SwitchProps) {
	return (
		<button
			id={id}
			type="button"
			role="switch"
			className="switch"
			aria-checked={checked}
			aria-label={label}
			disabled={disabled}
			onClick={() => onChange(!checked)}
		>
			<span />
		</button>
	);
}

interface SegmentsProps<T extends string> {
	id?: string;
	label: string;
	value: T;
	options: { value: T; label: string }[];
	onChange: (value: T) => void;
}

/** A few choices side by side, all visible at once. */
export function Segments<T extends string>({ id, label, value, options, onChange }: SegmentsProps<T>) {
	const name = useId();
	return (
		<div id={id} className="segments" role="radiogroup" aria-label={label}>
			{options.map((option) => (
				<label key={option.value}>
					<input
						type="radio"
						name={name}
						className="visually-hidden"
						checked={value === option.value}
						onChange={() => onChange(option.value)}
					/>
					{option.label}
				</label>
			))}
		</div>
	);
}

const MEMORY_STEP = 512;

interface MemoryProps {
	id?: string;
	value: number;
	onChange: (value: number) => void;
	/** Called when the user lets go, for pages that save immediately. */
	onCommit?: (value: number) => void;
}

/** Memory slider over the real amount of memory in this PC. */
export function MemoryControl({ id, value, onChange, onCommit }: MemoryProps) {
	const total = app.use((state) => state.info.memory_total_mb);
	const max = Math.max(MEMORY_STEP * 2, Math.floor(total / MEMORY_STEP) * MEMORY_STEP);
	const risky = isRiskyMemory(value, total);
	const commit = () => onCommit?.(value);
	const percent = ((value - 1024) / Math.max(1, max - 1024)) * 100;
	return (
		<div className={`memory ${risky ? 'risky' : ''}`}>
			<input
				id={id}
				type="range"
				min={1024}
				max={max}
				step={MEMORY_STEP}
				value={value}
				style={{ '--fill': `${percent}%` } as React.CSSProperties}
				aria-valuetext={formatMemory(value)}
				onChange={(event) => onChange(event.target.valueAsNumber)}
				onPointerUp={commit}
				onKeyUp={commit}
			/>
			<output>{formatMemory(value)}</output>
			<p>
				{risky
					? `This leaves little of your ${formatMemory(total)} for Windows.`
					: `Out of ${formatMemory(total)} in this PC.`}
			</p>
		</div>
	);
}

export function EmptyState({
	sprite,
	title,
	children,
	action,
}: {
	sprite: SpriteName;
	title: string;
	children: ReactNode;
	action?: ReactNode;
}) {
	return (
		<div className="empty">
			<Sprite name={sprite} />
			<h2>{title}</h2>
			<p>{children}</p>
			{action}
		</div>
	);
}

interface DialogProps {
	title: string;
	onClose: () => void;
	children: ReactNode;
	narrow?: boolean;
	wide?: boolean;
}

/** A modal window. The native dialog element traps focus and closes on Escape. */
export function Dialog({ title, onClose, children, narrow, wide }: DialogProps) {
	const ref = useRef<HTMLDialogElement>(null);
	const titleId = useId();
	useEffect(() => {
		const dialog = ref.current;
		dialog?.showModal();
		return () => dialog?.close();
	}, []);
	return (
		<dialog
			ref={ref}
			className={`dialog ${narrow ? 'narrow' : wide ? 'wide' : ''}`}
			aria-labelledby={titleId}
			onCancel={(event) => {
				// Selects and file inputs inside the dialog also send cancel events.
				if (event.target !== ref.current) return;
				event.preventDefault();
				onClose();
			}}
		>
			<header>
				<h2 id={titleId}>{title}</h2>
				<button type="button" className="icon-button" aria-label="Close" onClick={onClose}>
					<X />
				</button>
			</header>
			{children}
		</dialog>
	);
}

export function Toasts() {
	const list = toasts.use((state) => state.list);
	return (
		<div className="toasts" role="status" aria-live="polite">
			<AnimatePresence initial={false}>
				{list.map((toast) => (
					<m.div
						key={toast.id}
						layout="position"
						className={`toast ${toast.kind}`}
						initial={{ opacity: 0, x: 24 }}
						animate={{ opacity: 1, x: 0 }}
						exit={{ opacity: 0, x: 24 }}
						transition={{ duration: 0.16, ease: 'easeOut' }}
					>
						<span>{toast.message}</span>
						<button
							type="button"
							className="icon-button"
							aria-label="Dismiss"
							onClick={() => dismissToast(toast.id)}
						>
							<X />
						</button>
					</m.div>
				))}
			</AnimatePresence>
		</div>
	);
}

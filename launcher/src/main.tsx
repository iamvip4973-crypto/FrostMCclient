import '@fontsource/chakra-petch/latin-600.css';
import '@fontsource/chakra-petch/latin-700.css';
import '@fontsource/ibm-plex-sans/latin-400.css';
import '@fontsource/ibm-plex-sans/latin-500.css';
import '@fontsource/ibm-plex-sans/latin-600.css';
import './styles/base.css';
import './styles/controls.css';
import './styles/shell.css';
import './styles/pages.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { toAppError } from './api';
import { App, StartupFailure } from './App';
import { boot } from './state';

// The browser's own menu (Reload, Save as) makes no sense in a launcher. Text fields
// keep theirs for copy and paste.
window.addEventListener('contextmenu', (event) => {
	if (!(event.target instanceof Element && event.target.closest('input, textarea'))) {
		event.preventDefault();
	}
});

const root = createRoot(document.getElementById('root') as HTMLElement);
boot().then(
	() =>
		root.render(
			<StrictMode>
				<App />
			</StrictMode>,
		),
	(error: unknown) => root.render(<StartupFailure error={toAppError(error)} />),
);

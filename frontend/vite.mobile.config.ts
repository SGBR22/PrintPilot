import { mergeConfig } from 'vite';

import desktop from './vite.config';

/** Сборка мобильного интерфейса: тот же код, свой вход и своя папка. */
export default mergeConfig(desktop, {
  server: { port: 1421 },
  build: {
    outDir: 'dist-mobile',
    rollupOptions: { input: 'mobile.html' },
  },
});

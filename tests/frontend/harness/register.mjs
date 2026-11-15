// Preloaded with: node --import ./tests/frontend/harness/register.mjs --test ...
import { register } from 'node:module';

register('./loader.mjs', import.meta.url);

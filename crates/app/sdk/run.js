// Prints the film a script makes. A script that exports a function is given
// the values from `--set name=value`.
import { pathToFileURL } from 'node:url';
const [file, given] = process.argv.slice(-2);
const log = console.log;
console.log = console.error;
const made = (await import(pathToFileURL(file).href)).default;
const film = typeof made === 'function' ? await made(JSON.parse(given)) : await made;
if (!film || film.arcx !== 1) throw new Error('the script must `export default` a film({ ... }) or a function that returns one');
log(JSON.stringify(film));

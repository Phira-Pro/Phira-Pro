// Inline all local resources for a single offline, double-clickable file.
import {readFileSync, mkdirSync, writeFileSync} from 'node:fs';
import {dirname, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

const read=file=>readFileSync(new URL(file,import.meta.url),'utf8');
const output=process.argv[2]?resolve(process.argv[2]):
  fileURLToPath(new URL('../../dist/plugins/Phira-Studio.html',import.meta.url));
const html=read('index.html')
  .replace('<link rel="stylesheet" href="editor.css">',()=>'<style>\n'+read('editor.css')+'</style>')
  .replace(/<script src="([\w.-]+\.js)"><\/script>/g,(_,file)=>'<script>\n'+read(file)+'</script>');
mkdirSync(dirname(output),{recursive:true});
writeFileSync(output,html);
console.log(output);

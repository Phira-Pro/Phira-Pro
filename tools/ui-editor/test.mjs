import assert from 'node:assert/strict';
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';

const source=['model','archive','export'].map(f=>readFileSync(new URL('./'+f+'.js',import.meta.url),'utf8'));
const {Studio,Archive,Exporter}=new Function(source.join('\n')+'\nreturn {Studio,Archive,Exporter};')();
const project=Studio.create();
project.id='studio.starfall';
const zip=Exporter.zip(project);
assert.deepEqual(Archive.open(zip),project);
assert.deepEqual(Archive.open(new TextEncoder().encode(JSON.stringify(project))),project);
assert.ok(Exporter.files(project)['main.rhai'].includes('open:"play"'));
const broken=zip.slice();
broken[100]^=1;
assert.throws(()=>Archive.open(broken));
assert.throws(()=>Archive.open(zip.slice(0,-1)));
assert.throws(()=>Exporter.zip({...project,id:'../bad'}));
const empty=Studio.create(true);
const home=empty.pages[0];
home.nodes.push(Studio.node('button','n1',{action:'search'}));
assert.throws(()=>Exporter.zip(empty),/谱面列表/);
home.nodes[0].action='settings';
assert.ok(!JSON.parse(Exporter.files(empty)['manifest.json']).permissions.includes('library.read'));
home.nodes[0].x=NaN;
assert.throws(()=>Exporter.zip(empty));
const s={search:'mira',order:0,index:0,selected:4};
assert.equal(Studio.query(project.pages[1],s).chart.name,'Afterglow');
assert.equal(Studio.query(project.pages[1],s).visible.length,2);
assert.equal(Studio.query(project.pages[1],{...s,empty:true}).chart,undefined);
const custom=structuredClone(project);
custom.id='studio.custom';
const panel=Studio.page('page1','自定义页面');
custom.pages.push(panel);
custom.pages[0].nodes.push(Studio.node('button','n101',{action:'page1'}));
custom.images.img1='iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=';
for(const [i,kind] of Object.keys(Studio.types).entries()) {
  panel.nodes.push(Studio.node(kind,'n20'+i,{text:'中文 " } // \\ 字符',motion:Object.keys(Studio.motions)[i%6],image:'img1',action:'back'}));
}
for(const [i,binding] of Object.keys(Studio.bindings).entries()) panel.nodes.push(Studio.node('song','n30'+i,{binding}));
assert.deepEqual(Archive.open(Exporter.zip(custom)),custom);
assert.throws(()=>Exporter.zip({...custom,images:{img1:'not a png'}}));
if(process.argv[2]) {
  writeFileSync(join(process.argv[2],'starfall.zip'),zip);
  writeFileSync(join(process.argv[2],'custom.zip'),Exporter.zip(custom));
}
console.log('Phira Studio model, validation and ZIP round trips passed.');

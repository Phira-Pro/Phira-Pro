// Build the theme's original geometric textures and glyphs offline with Node.js 22.2+.
// The game reads the resulting uiImages map and needs no JavaScript runtime.
import { crc32, deflateSync } from 'node:zlib';
import { writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const images = {};
let seed = 10965, pixels = 0;
const rand = () => (seed = Math.imul(seed,1664525) + 1013904223 >>> 0) / 4294967296;
const clamp = x => Math.max(0,Math.min(1,x));
const byte = x => Math.max(0,Math.min(255,Math.round(x)));
const blend = (a,b,k) => a.map((x,i) => x + (b[i]-x)*clamp(k));
const tau = Math.PI*2;
function u32(n) {
    const b=Buffer.alloc(4);
    b.writeUInt32BE(n);
    return b;
}
function chunk(name,data) {
    const body=Buffer.concat([Buffer.from(name),data]);
    return Buffer.concat([u32(data.length),body,u32(crc32(body))]);
}
class Texture {
    constructor(w,h) {
        this.w=w;
        this.h=h;
        this.data=Buffer.alloc(w*h*4);
    }
    plot(x,y,c,a=1) {
        const i=(y*this.w+x)*4, p=this.data;
        const f=clamp(a), b=(1-f)*p[i+3]/255;
        if (f+b===0) return;
        for (let k=0;k<3;k++) p[i+k]=byte((c[k]*f+p[i+k]*b)/(f+b));
        p[i+3]=byte(255*(f+b));
    }
    fill(fn) {
        for (let y=0;y<this.h;y++) for(let x=0;x<this.w;x++) fn(x,y);
    }
    triangle(points,c,a) {
        const [p,q,r]=points;
        const X=points.map(p=>p[0]),Y=points.map(p=>p[1]);
        const edge=(p,q,x,y)=>(x-p[0])*(q[1]-p[1])-(y-p[1])*(q[0]-p[0]);
        const sign=Math.sign(edge(p,q,...r));
        if (!sign) return;
        const xmax=Math.min(this.w-1,Math.max(...X)),ymax=Math.min(this.h-1,Math.max(...Y));
        for(let y=Math.max(0,Math.ceil(Math.min(...Y)));y<=ymax;y++) {
            for(let x=Math.max(0,Math.ceil(Math.min(...X)));x<=xmax;x++) {
                if (sign*edge(p,q,x,y)>=0&&sign*edge(q,r,x,y)>=0&&sign*edge(r,p,x,y)>=0) this.plot(x,y,c,a);
            }
        }
    }
    line(x1,y1,x2,y2,r,c,a=1) {
        let dx=x2-x1,dy=y2-y1;
        const pad=r+1, len=Math.max(.0001,dx*dx+dy*dy);
        for(let y=Math.max(0,Math.floor(Math.min(y1,y2)-pad));y<=Math.min(this.h-1,Math.max(y1,y2)+pad);y++) {
            for(let x=Math.max(0,Math.floor(Math.min(x1,x2)-pad));x<=Math.min(this.w-1,Math.max(x1,x2)+pad);x++) {
                const t=clamp(((x-x1)*dx+(y-y1)*dy)/len);
                this.plot(x,y,c,clamp(r+.5-Math.hypot(x-x1-t*dx,y-y1-t*dy))*a);
            }
        }
    }
    save(name) {
        const stride=this.w*4, raw=Buffer.alloc((stride+1)*this.h);
        for (let y=0;y<this.h;y++) {
            const j=y*(stride+1);
            raw[j]=1;
            for (let i=0;i<stride;i++) {
                const k=y*stride+i;
                raw[j+1+i]=this.data[k]-(i<4?0:this.data[k-4]);
            }
        }
        const header=Buffer.concat([u32(this.w),u32(this.h),Buffer.from([8,6,0,0,0])]);
        const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',header),
            chunk('IDAT',deflateSync(raw,{level:9})),chunk('IEND',Buffer.alloc(0))]);
        images[name]=png.toString('base64');
        pixels+=this.w*this.h;
    }
}

const white=[255,255,255], rose=[255,158,164];
const smooth=t=>clamp(t)**2*(3-2*clamp(t));
// Convert the original illustration to the menu texture budget. Keep the historic dusk key.
const wallpaper=execFileSync('ffmpeg',['-v','error','-i',fileURLToPath(new URL('art/winter.png',import.meta.url)),
    '-vf','scale=896:504:flags=lanczos','-pix_fmt','rgb24','-frames:v','1','-f','image2pipe','-vcodec','png','pipe:1'],
    {maxBuffer:4*1024*1024});
images.dusk=wallpaper.toString('base64');
pixels+=896*504;

// Duplicate a single field vertically. The loop moves exactly half a texture.
const snow=new Texture(240,240);
for(let i=0;i<152;i++) {
    const x=rand()*240,y=rand()*120,size=.28+rand()**5*1.38;
    for(const offset of [-120,0,120,240]) {
        const cy=y+offset;
        snow.line(x,cy,x-.25,cy+.45,size*1.7,white,.1);
        snow.line(x,cy,x-.25,cy+.45,size,white,.52/(size+.54));
    }
}
snow.save('snow');

// A rose disc with a fine, clipped mountain pattern and a solid paper-white edge.
const disc=new Texture(512,512);
const peaks=new Texture(512,512);
for (const [x,y,w] of [[92,-18,198],[38,34,174],[249,71,244],[283,-72,210],
    [174,287,130],[414,146,253],[304,271,162],[82,196,156],[443,348,97]]) {
    const bottom=y+w*1.61;
    for (const [a,b,c,d] of [[x,y,x+w,bottom],[x+w,bottom,x-w,bottom],[x-w,bottom,x,y]]) {
        peaks.line(a,b,c,d,1.1,white);
    }
}
disc.fill((x,y)=>{
    const d=Math.hypot(x-255.5,y-255.5);
    if(d>253) return;
    const color=blend([255,104,172],[202,79,135],y/512);
    disc.plot(x,y,color);
    disc.plot(x,y,[120,13,72],peaks.data[4*(512*y+x)+3]/255*(.047+.092*y/512));
    if(d>209) disc.plot(x,y,[110,14,62],Math.exp((Math.min(d,227)-227)/6.4)*(.19-.105*(y-256)/256));
    if(d>226) disc.plot(x,y,white,clamp(d-226));
    disc.data[4*(512*y+x)+3]=byte(255*clamp(252.5-d));
});
disc.save('disc');

// The pattern drifts inside a feathered circular mask.
const drift=new Texture(204,204);
for(const [x,y,w] of [[70,32,57],[31,54,62],[102,-39,71],[93,104,57],[137,29,67],[144,126,59],[17,124,55]]){
    const end=y+1.68*w;
    for(const [a,b,c,d] of [[x,y,x+w,end],[x+w,end,x-w,end],[x-w,end,x,y]])
        drift.line(a,b,c,d,.62,white,.93);
}
drift.fill((x,y)=>{
    const i=(y*204+x)*4+3;
    drift.data[i]=byte(drift.data[i]*smooth((82-Math.hypot(x-101.5,y-101.5))/17));
});
drift.save('drift');

// Tapered clusters keep the halo quiet at rest and uneven as it pulses.
const rim=new Texture(280,280);
for(let i=0;i<192;i++){
    const theta=i*tau/192,x=Math.cos(theta),y=Math.sin(theta);
    const peak=Math.pow(Math.abs(Math.sin(3*theta+1.1)),6);
    const len=3+peak*13+rand()**2*9+Math.sin(7*theta)**4*3;
    rim.line(139.5+x*109,139.5+y*109,139.5+x*(109+len),139.5+y*(109+len),
        .97,i%16===0?rose:white,.27+rand()*.46);
}
rim.save('rim');

// Alpha mask with a consistent angled cut across all controls.
const cut=new Texture(192,68);
cut.fill((x,y)=>{
    const a=Math.abs(x-95.5+(y-33.5)*.144)-85;
    const b=Math.abs(y-33.5)-28;
    cut.plot(x,y,white,clamp(5.94-Math.hypot(Math.max(0,a),Math.max(0,b))));
});
cut.save('cut');
const spectrum=new Texture(256,12);
const stops=[[64,154,255],[64,196,204],[124,214,115],[236,197,89],[223,92,106],[156,86,172],[66,62,150],[37,37,50]];
spectrum.fill((x,y)=>{
    const t=x/256*(stops.length-1), i=Math.floor(t);
    spectrum.plot(x,y,blend(stops[i],stops[i+1],t-i));
});
spectrum.save('spectrum');

// Each path is an original 48px white glyph, tinted by the host when needed.
const glyph=(name,paths)=>{
    const t=new Texture(48,48);
    for(const p of paths) for(let i=2;i<p.length;i+=2)t.line(p[i-2],p[i-1],p[i],p[i+1],2.2,white);
    t.save(name);
};
const ring=(cx,cy,r,start=0,end=tau)=>Array.from({length:41},(_,i)=>{
    const q=start+(end-start)*i/40;
    return [cx+r*Math.cos(q),cy+r*Math.sin(q)];
}).flat();
const tile=new Texture(144,98);
tile.fill((x,y)=>{
    const dx=x-71.5+(y-48.5)*20/97;
    const shade=1-.16*Math.exp(-Math.max(0,61-dx)/3);
    tile.plot(x,y,white.map(c=>shade*c),clamp(62.15-Math.abs(dx)));
});
tile.save('tile');
glyph('wave',[[6,21,6,27],[15,11,15,37],[24,5,24,43],[33,14,33,34],[42,20,42,28]]);
glyph('clock',[ring(24,24,18),[24,13,24,24,32,29]]);
glyph('replay',[ring(24,25,16,-2.62,2.54),[7,7,9,18,20,16],[21,18,30,25,21,32,21,18]]);
glyph('stack',[[4,15,24,5,44,15,24,25,4,15],[4,24,24,34,44,24],[4,33,24,43,44,33]]);
glyph('shuffle',[[5,13,13,13,34,35,43,35],[5,35,13,35,19,29],[29,18,34,13,43,13],[36,6,43,13,36,20],[36,28,43,35,36,42]]);
glyph('folder',[[4,11,19,11,24,16,44,16,44,39,4,39,4,11],[4,22,44,22]]);

// Rounded, hand-lettered PRO with an ink shadow inside the wordmark texture.
const mark=new Texture(260,112);
const face=new Texture(260,112);
for(const path of [[22,81,22,20,47,20],ring(47,39,19,-tau/4,tau/4),[47,58,22,58],
    [98,81,98,20,123,20],ring(123,39,19,-tau/4,tau/4),[123,58,98,58],
    [121,58,144,81],ring(205,50.5,31)]) {
    for(let i=2;i<path.length;i+=2)face.line(path[i-2],path[i-1],path[i],path[i+1],9.55,white);
}
const ink=(x,y)=>x<0||y<0||x>=face.w||y>=face.h?0:face.data[(y*face.w+x)*4+3]/255;
mark.fill((x,y)=>{
    let shadow=0;
    for(let u=-10;u<=10;u+=2) for(let v=-10;v<=10;v+=2)
        shadow+=ink(x+u,y-6+v)*Math.exp(-(u*u+v*v)/54);
    mark.plot(x,y,[94,12,61],shadow*.0105);
    mark.plot(x,y,white,ink(x,y));
});
mark.save('wordmark');

// 8 × 6 cells, with a transparent margin for hardware filtering. Shapes are on a 48-unit grid.
const atlas=new Texture(320,240);
const draw=(i,paths,weight=1.85,c=white,alpha=1)=>{
    const x=i%8*40+19.5,y=Math.floor(i/8)*40+19.5;
    for(const p of paths) for(let j=2;j<p.length;j+=2) {
        atlas.line(x+(p[j-2]-24)*.8,y+(p[j-1]-24)*.8,x+(p[j]-24)*.8,y+(p[j+1]-24)*.8,
            weight*.8,c,alpha);
    }
};
const radial=(count,fn)=>Array.from({length:count+1},(_,i)=>{
    const a=tau*i/count-tau/4;
    return [24+Math.cos(a)*fn(i),24+Math.sin(a)*fn(i)];
}).flat();
const gear=[radial(32,i=>[20,20,15.9,15.9][i%4]),ring(24,24,6.4)];
const note=[ring(18,32,5.5),[23.5,32,23.5,11,34,9]];
const wave=[[16,20,16,29],[24,14,24,34],[32,17,32,29]];
const star=radial(10,i=>i%2?10:20);
const xmark=[[17,17,31,31],[17,31,31,17]];
draw(0,gear,1.65);
draw(1,[ring(24,24,19),...wave],2.05);
draw(2,[[12,7,36,7,34,22,30,28,24,30,18,28,14,22,12,7],[12,12,5,12,6,20,15,23],[36,12,43,12,42,20,33,23],[24,30,24,41],[15,41,33,41]]);
draw(3,[[6,15,24,5,42,15,24,25,6,15],[6,24,24,34,42,24],[6,33,24,43,42,33]]);
draw(4,[[6,6,35,6,35,35,6,35,6,6],[15,42,42,42,42,15],ring(18,26,3.2),[21,26,21,14,26,14]]);
draw(5,[[8,31,5,24,6,16,11,10,19,6,29,6,37,10,42,16,43,23,40,31,33,36,23,38,15,36,6,41,8,31],[15,19,33,19],[15,26,25,26]]);
draw(6,[star]);
draw(7,[ring(24,24,18),[24,12,24,24,33,29]]);
draw(8,[ring(24,25,17,-2.6,2.59),[7,6,9,17,19,14],[21,18,30,25,21,32,21,18]]);
draw(9,[[5,11,18,11,22,16,43,16,43,38,5,38,5,11],[5,21,43,21]]);
draw(10,[ring(24,16,9),[8,41,9,34,14,30,24,28,34,30,39,34,40,41]]);
draw(11,[ring(24,24,19),[20,15,32,24,20,33,20,15]],2.25);
draw(12,[ring(24,24,19),[27,11,16,26,24,26,21,37,33,21,25,21,27,11]],2.05);
draw(13,[ring(24,24,19),...xmark],2.2);
draw(14,[ring(20,20,13),[30,30,41,41]],2.75);
draw(15,[[30,8,14,24,30,40]],3.1);
draw(16,[[7,15,40,15,34,9],[40,33,7,33,13,39]],2.75);
draw(17,[[6,13,14,13,33,35,41,35],[6,35,14,35,19,29],[29,18,33,13,41,13],[35,7,41,13,35,19],[35,29,41,35,35,41]],2.6);
draw(18,[[11,19,24,32,37,19]],2.9);
draw(19,[[9,9,39,39],[9,39,39,9]],2.6);
// Four groups of five modifier glyphs. Their order matches the columns in mod_page.
draw(20,[[9,24,39,24],[24,9,24,39]],2.8);
draw(21,[[11,8,37,8,37,41,24,32,11,41,11,8]]);
draw(22,[ring(24,24,16,-2.52,2.7),[8,6,10,18,21,15]],2.35);
draw(23,note,2.25);
draw(24,[ring(24,24,18),[24,20,24,33],[24,13,24,14]],2.2);
draw(25,[[24,41,8,25,6,18,8,12,14,9,20,10,24,15,28,10,34,9,40,12,42,18,40,25,24,41]]);
draw(26,[[7,19,7,8,18,8],[30,8,41,8,41,19],[41,29,41,40,30,40],[18,40,7,40,7,29],ring(24,24,5)]);
draw(27,[ring(24,24,17),[11,37,37,11]],2.15);
draw(28,[[6,18,13,18,23,9,23,39,13,30,6,30,6,18],ring(22,24,11,-1,1),ring(22,24,19,-.95,.95)]);
draw(29,[[24,5,29,19,41,24,29,29,24,43,19,29,7,24,19,19,24,5],[36,7,36,15],[32,11,40,11]]);
draw(30,[ring(24,24,15),ring(24,24,6),[24,4,24,13],[24,35,24,44],[4,24,13,24],[35,24,44,24]]);
draw(31,[[14,32,8,30,6,21,8,14,14,8,24,5,34,8,40,14,42,21,40,30,34,32,33,40,15,40,14,32],
    ring(17,23,3),ring(31,23,3),[21,36,21,40],[27,36,27,40]]);
draw(32,[[5,18,14,8,34,8,43,18,24,41,5,18,43,18],[14,8,24,41,34,8]]);
for(let i=0;i<5;i++) {
    draw(33,[[8,8+i*8,40,8+i*8]],2.25,white,.15+i*.21);
    draw(34,[[8,8+i*8,40,8+i*8]],2.25,white,.99-i*.21);
}
draw(35,[[8,14,40,14,40,37,8,37,8,14],[24,14,24,7],[18,22,18,26],[30,22,30,26],[20,32,28,32]]);
draw(36,[[24,6,24,42],[6,32,17,14,17,32,6,32],[42,32,31,14,31,32,42,32]]);
draw(37,[[25,6,16,9,10,14,7,23,10,33,17,39,27,41,35,38,41,30,32,31,25,27,21,20,21,13,25,6]]);
draw(38,[ring(24,32,18,-tau/2,0),ring(24,32,11,-tau/2,0),ring(24,32,4,-tau/2,0)]);
draw(39,[[7,35,7,13,24,5,41,13,41,35,24,43,7,35],[7,13,24,22,41,13],[24,22,24,43],[6,42,42,6]]);
// Wide decorations are sampled as one continuous region.
for(let i=0;i<10;i++){
    const x=3+i*7.96;
    atlas.line(x,214,x,226,2.92,stops[Math.round(i*7/9)]);
}
for(const [x,y,r] of [[102,204,23],[137,217,14],[185,195,29],[200,213,22],[239,203,16],[285,218,24]]) {
    const bottom=Math.min(238,y+r*1.73);
    for(const [a,b,c,d] of [[x,y,x+r,bottom],[x+r,bottom,x-r,bottom],[x-r,bottom,x,y]])
        atlas.line(a,Math.max(b,201),c,Math.max(d,201),.9,white,.75);
}
atlas.save('symbols');
if(pixels>1024*1024 || Object.keys(images).length>16) throw Error('API v7 texture budget exceeded');
writeFileSync(process.argv[2]??new URL('images.json',import.meta.url),JSON.stringify(images)+'\n');
console.log(Object.keys(images).length+' textures, '+pixels+' pixels');

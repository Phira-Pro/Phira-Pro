// Deterministic sample artwork for preview. The game resolves the actual
// artwork by cover key unless the user chooses a fixed background.
const sampleCover = (() => {
  const cache=[];
  return index=>{
    if(cache[index]) return cache[index];
    const canvas=document.createElement('canvas');
    canvas.width=1280; canvas.height=720;
    const g=canvas.getContext('2d');
    let seed=42+index;
    const random=()=>((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296);
    const ramp=(a,b,stops)=>{
      const grad=g.createLinearGradient(0,a,0,b);
      stops.forEach((s,i)=>grad.addColorStop(i/(stops.length-1),s));
      return grad;
    };
    function circle(x,y,r,color) {
      g.fillStyle=color;
      g.beginPath(); g.arc(x,y,r,0,Math.PI*2); g.fill();
    }
    function polygon(points,color) {
      g.fillStyle=color;
      g.beginPath();
      for(const [x,y] of points) g.lineTo(x,y);
      g.closePath(); g.fill();
    }
    const x=913-index%3*72, y=248+index%3*17;
    g.fillStyle=ramp(0,490,['#101351','#413DA9','#8264ED','#D486D4','#FFB685','#FFE7AB']);
    g.fillRect(0,0,1280,720);
    const light=g.createRadialGradient(x,y,32,x,y,384);
    light.addColorStop(0,'#FFD2B6C0'); light.addColorStop(0.6,'#FF82B036'); light.addColorStop(1,'#FF8FE200');
    circle(x,y,384,light);
    for(let i=0;i<720;i++) {
      const a=random()*1280,b=random()*389,r=random()**6*1.5+0.32;
      g.globalAlpha=(1-b/415)*(0.35+random()*0.64);
      circle(a,b,r,'#FAF6FF');
      if(i%28===0) polygon([[a-4,b],[a-0.7,b-0.8],[a,b-6],[a+0.7,b-0.8],[a+4,b],[a+0.7,b+0.8],[a,b+6],[a-0.7,b+0.8]],'#FFFFFF');
    }
    g.globalAlpha=1;
    for(let i=0;i<5;i++) {
      const a=458+random()*745,b=70+random()*212,w=52+random()*154;
      const trail=g.createLinearGradient(a,b,a+w,b-w*0.57);
      trail.addColorStop(0,'#FFF8FAFA');trail.addColorStop(1,'#FCF4FF00');
      polygon([[a,b],[a+w,b-w*0.57],[a+1,b+1.6]],trail);
      circle(a,b,1.9,'#FFF8DF');
    }
    for(const radius of [118,141]) {
      g.strokeStyle='#FFEDD658';g.lineWidth=1;
      g.beginPath();g.arc(x,y,radius,0,Math.PI*2);g.stroke();
    }
    circle(x,y,100,ramp(y-100,y+100,['#FFF9ED','#FFE6CA','#FFB496']));
    circle(x-123,y-67,4,'#FFEFDB');
    for(let i=0;i<68;i++) {
      const a=random()*1480-240,b=random()*174+254,w=50+random()*244;
      polygon([[a,b],[a+w*0.34,b-2],[a+w*0.43,b-4-random()*5],[a+w,b-5],[a+w*0.49,b+1]],'#FFE4EE35');
    }
    const horizon=498;
    // Recursive ridges form small facets in the inclined faces of the mountains.
    function ridge(points,paint,rough=11) {
      const path=[];
      function section([a,b],[c,d],r) {
        if(c-a<4) { path.push([a,b]); return; }
        const mid=[(a+c)/2,(b+d)/2+(random()-0.5)*r];
        section([a,b],mid,r*0.68); section(mid,[c,d],r*0.68);
      }
      for(let i=1;i<points.length;i++) section(points[i-1],points[i],rough);
      polygon([...path,points.at(-1),[1280,horizon],[0,horizon]],paint);
    }
    ridge([[0,299],[470,321],[586,384],[701,306],[768,365],[804,342],[903,407],[966,359],[995,387],[1128,286],[1280,406]],ramp(292,498,['#9A68BF','#FFADAE']),26);
    ridge([[0,378],[578,397],[688,338],[770,421],[818,393],[897,442],[970,412],[1070,366],[1118,381],[1248,259],[1280,287]],ramp(276,498,['#4B439B','#AC79CE']),21);
    ridge([[0,222],[405,344],[570,386],[647,447],[712,431],[856,485],[966,478],[1169,398],[1280,370]],ramp(266,498,['#272574','#68519F']),17);
    ridge([[0,244],[427,389],[593,456],[720,493],[850,498],[1000,495],[1122,468],[1280,405]],'#39316F',10);
    g.save();g.translate(0,horizon*2);g.scale(1,-1);
    g.drawImage(canvas,0,0,1280,horizon,0,0,1280,horizon);g.restore();
    g.fillStyle=ramp(horizon,720,['#FFB4DB56','#734EADA0','#302979DA']);
    g.fillRect(0,horizon,1280,223);
    for(let i=0;i<630;i++) {
      const h=random()*225;
      g.fillStyle=i%2?'#A095EE47':'#3C2C7442';
      g.fillRect(random()*1280,horizon+h,20+random()*90,random()*2);
      if(i%4===0) {
        g.fillStyle='#FFE1BB88';
        g.fillRect(x+(random()-0.61)*(83+h),horizon+h*0.69,random()*52,random()*2+0.3);
      }
    }
    function tree(a,b,h) {
      for(let i=0;i<8;i++) {
        const w=(1.8+i)*h*0.018, y=b-h+i*h*0.096;
        polygon([[a-w,y+h*0.28],[a,y],[a+w,y+h*0.28],[a,y+h*0.24]],'#17163F');
      }
      g.fillRect(a-h/70,b-h*0.6,h/35,h*0.61);
    }
    for(let i=0;i<170;i++) {
      const a=1040+random()*245;
      tree(a,615-(a-1040)*0.38,12+random()**3*(a-1030)*0.75);
    }
    polygon([[0,380],[585,582],[745,623],[945,659],[845,690],[1280,720],[0,720]],'#17163F');
    polygon([[1280,516],[1100,581],[985,643],[856,675],[722,720],[1280,720]],'#17163F');
    for(let i=0;i<160;i++) {
      const a=random()*710;
      tree(a,411+a*0.33,14+random()**2*(730-a)*0.38);
    }
    if(index!==0) {
      const tinted=document.createElement('canvas');
      tinted.width=1280; tinted.height=720;
      const ctx=tinted.getContext('2d');
      ctx.filter='hue-rotate('+index*57+'deg)';
      ctx.drawImage(canvas,0,0);
      return cache[index]=tinted.toDataURL('image/jpeg',0.92);
    }
    return cache[index]=canvas.toDataURL('image/jpeg',0.94);
  };
})();

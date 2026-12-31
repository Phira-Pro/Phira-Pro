import test from 'node:test';
import assert from 'node:assert/strict';
import { TouchController } from '../../assets/rpen-editor/pro/touch.mjs';

function setup(id='notes', tool=1) {
  globalThis.document={addEventListener(){},querySelector(){return null;}};
  globalThis.window={addEventListener(type,listener){this[type]=listener;}};
  globalThis.phiraEditor={pointerMode:'edit'};
  globalThis.PointerEvent=class {constructor(type,options){Object.assign(this,{type,...options});}};
  let controller;
  globalThis.HTMLCanvasElement=class {
    constructor(){this.id=id;}
    closest(){return true;}
    setPointerCapture(){}
    dispatchEvent(event){event.target=this;controller.handle(event);}
  };
  const canvas=new HTMLCanvasElement();let placements=0,position=4;
  const editor={timeline:{scale:500,tool,down(){placements++;},up(){},drag:null},chartSeconds:()=>position,seek:time=>{position=time;},invalidate(){}};
  controller=new TouchController(editor,()=>{});
  function send(type,id,x,y,pointerType='touch'){const event={type,pointerId:id,pointerType,clientX:x,clientY:y,target:canvas,preventDefault(){this.prevented=true;},stopImmediatePropagation(){this.consumed=true;}};controller.handle(event);return event;}
  return{controller,editor,send,get placements(){return placements;},get position(){return position;}};
}
test('a two-finger gesture cancels placement and retains both pointers until release',()=>{
  const state=setup();state.send('pointerdown',1,10,20);state.send('pointerdown',2,110,20);
  assert.equal(state.controller.points.size,2);
  state.send('pointermove',2,210,20);assert.equal(state.editor.timeline.scale,1000);
  state.send('pointerup',2,210,20);state.send('pointerup',1,10,20);
  assert.equal(state.placements,0);assert.equal(state.controller.points.size,0);
});
test('single-finger placement commits once on release and never after cancellation',()=>{
  const state=setup();state.send('pointerdown',1,10,20);assert.equal(state.placements,0);state.send('pointerup',1,10,20);assert.equal(state.placements,1);
  state.send('pointerdown',2,10,20);state.send('pointercancel',2,10,20);assert.equal(state.placements,1);
});
test('navigation mode distinguishes taps from single finger seeking',()=>{
  const state=setup();state.controller.setMode('pan');
  state.send('pointerdown',1,10,20);state.send('pointerup',1,10,20);
  assert.equal(state.placements,1);assert.equal(state.position,4);
  state.send('pointerdown',2,10,20);state.send('pointermove',2,10,120);state.send('pointerup',2,10,120);
  assert.equal(state.placements,1);assert.equal(state.position,3.8);
  state.send('pointerdown',3,10,20);state.send('pointermove',3,10,25);assert.equal(state.position,3.8);
  state.send('pointermove',3,10,-80);assert.equal(state.position,4);
  state.send('pointermove',3,10,20);state.send('pointerup',3,10,20);
  assert.equal(state.placements,1);assert.equal(state.position,3.8);
  state.controller.setMode('box');assert.equal(globalThis.phiraEditor.pointerMode,'box');assert.equal(state.controller.points.size,0);
});

test('physical inputs interrupt pending touches without disabling later gestures',()=>{
  const state=setup('events',0);state.controller.setMode('pan');
  state.send('pointerdown',1,10,20);window.keydown({});
  assert.equal(state.controller.points.size,0);
  state.send('pointerdown',2,10,20);
  assert.equal(state.send('pointerdown',3,10,20,'mouse').consumed,undefined);
  assert.equal(state.controller.points.size,0);
  const target=state.send('pointerdown',4,10,20).target;
  window.wheel({target});assert.equal(state.controller.points.size,0);
  state.send('pointerdown',5,10,20);state.send('pointermove',5,10,120);state.send('pointerup',5,10,120);
  assert.equal(state.position,3.8);
});

test('hardware wheel reaches the editor once with modifiers and leaves menus alone',()=>{
  const state=setup();const events=[];const canvas=new HTMLCanvasElement();
  globalThis.WheelEvent=class {constructor(type,options){Object.assign(this,{type,...options});}};
  window.visualViewport={width:400,height:200,offsetLeft:0,offsetTop:0};
  document.elementFromPoint=(x,y)=>x===100&&y===100?canvas:null;
  canvas.dispatchEvent=e=>{events.push(e);return false;};
  assert.equal(state.controller.nativeWheel(.25,.5,-100,true,false,true,false),true);
  assert.equal(state.controller.nativeWheel(.5,.5,100),false);
  assert.equal(events.length,1);assert.equal(events[0].deltaY,-100);
  assert.equal(events[0].ctrlKey,true);assert.equal(events[0].altKey,true);
});

test('two-finger navigation seeks without notes, including staggered release',()=>{
  const state=setup();state.controller.setMode('pan');
  state.send('pointerdown',1,20,50);state.send('pointerdown',2,120,50);
  state.send('pointermove',1,20,150);state.send('pointermove',2,120,150);
  assert.equal(state.position,3.8);
  state.send('pointerup',2,120,150);
  state.send('pointermove',1,20,50);state.send('pointerup',1,20,50);
  assert.equal(state.placements,0);assert.equal(state.position,3.8);
  state.send('pointerdown',3,20,50);state.send('pointerup',3,20,50);
  assert.equal(state.placements,1);
});

test('navigation mode forwards single event taps and cancels interrupted taps',()=>{
  const state=setup('events',0);let events=0;
  state.editor.timeline.eventInteraction={down(){events++;},up(){}};
  state.controller.setMode('pan');
  state.send('pointerdown',1,20,50);assert.equal(events,0);
  state.send('pointerup',1,20,50);assert.equal(events,1);
  state.send('pointerdown',2,20,50);state.send('pointercancel',2,20,50);assert.equal(events,1);
  state.send('pointerdown',3,20,50);state.send('pointerdown',4,120,50);
  state.send('pointerup',3,20,50);state.send('pointerup',4,120,50);assert.equal(events,1);
});

test('touch scrolling leaves mouse input and preview canvases unchanged',()=>{
  const mouse=setup();mouse.controller.setMode('pan');
  assert.equal(mouse.send('pointerdown',1,20,50,'mouse').consumed,undefined);
  assert.equal(mouse.controller.points.size,0);
  const preview=setup('realtime-preview');preview.controller.setMode('pan');
  assert.equal(preview.send('pointerdown',1,20,50).consumed,undefined);
  assert.equal(preview.controller.points.size,0);
});

test('navigation mode supports all four note tools and pending Hold completion',()=>{
  for(const tool of [1,2,3,4]) {
    const state=setup('notes',tool);state.controller.setMode('pan');
    state.send('pointerdown',1,20,50);state.send('pointerup',1,20,50);
    assert.equal(state.placements,1);
  }
  const state=setup('notes',0);state.editor.timeline.pendingHold={};
  assert.equal(state.send('pointerdown',1,20,50).consumed,true);
  state.send('pointerup',1,20,50);assert.equal(state.placements,1);
});

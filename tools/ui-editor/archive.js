// The client accepts flat ZIPs. Store the generated UTF-8 files verbatim. On
// reopen, read only the editor JSON and PNG map, never the supplied script.
const Archive = (() => {
  const encoder=new TextEncoder(), decoder=new TextDecoder('utf-8',{fatal:true});
  const max=2*1024*1024;
  const {check,validate}=Studio;
  const table=Uint32Array.from({length:256},(_,x)=>{
    for(let i=0;i<8;i++) x=(x>>>1) ^ (x&1 ? 0xedb88320 : 0);
    return x;
  });
  function crc(data) {
    let n=0xffffffff;
    for(const x of data) n=table[(n^x)&255]^(n>>>8);
    return (n^0xffffffff)>>>0;
  }
  function header(length, fields) {
    const view=new DataView(new ArrayBuffer(length));
    for(const [offset,size,value] of fields) {
      if(size===4) view.setUint32(offset,value,true);
      else view.setUint16(offset,value,true);
    }
    return new Uint8Array(view.buffer);
  }
  function pack(files) {
    const local=[], central=[];
    let offset=0, length=0;
    for(const [path,content] of Object.entries(files)) {
      const name=encoder.encode(path), data=encoder.encode(content), sum=crc(data);
      const shared=[[4,2,20],[6,2,2048],[12,2,33],[14,4,sum],[18,4,data.length],[22,4,data.length],[26,2,name.length]];
      local.push(header(30,[[0,4,0x04034b50],...shared]),name,data);
      central.push(header(46,[[0,4,0x02014b50],[4,2,20],...shared.map(([i,...rest])=>[i+2,...rest]),[42,4,offset]]),name);
      offset+=30+name.length+data.length;
      length+=46+name.length;
    }
    const count=central.length/2;
    const end=header(22,[[0,4,0x06054b50],[8,2,count],[10,2,count],[12,4,length],[16,4,offset]]);
    check(offset+length+22<=max,'插件 ZIP 超过 2 MiB，请减少或缩小图片后重试');
    const result=new Uint8Array(offset+length+22);
    let pos=0;
    for(const part of [...local,...central,end]) { result.set(part,pos); pos+=part.length; }
    return result;
  }
  function open(buffer) {
    check(buffer.byteLength<=4*1024*1024,'工程文件过大');
    const data=new Uint8Array(buffer), v=new DataView(data.buffer);
    const u16=i=>v.getUint16(i,true), u32=i=>v.getUint32(i,true);
    if(data[0]!==80 || data[1]!==75) return validate(JSON.parse(decoder.decode(data)));
    const files=new Map();
    const err='请打开本编辑器导出的原始 ZIP，手写脚本请在客户端中导入';
    let pos=0;
    while(pos+30<=data.length && u32(pos)===0x04034b50) {
      check(u16(pos+8)===0 && u16(pos+6)===2048 && files.size<4,err);
      const start=pos+30, end=start+u16(pos+26);
      const name=decoder.decode(data.subarray(start,end));
      const next=end+u32(pos+18);
      const payload=data.subarray(end,next);
      check(!files.has(name) && u16(pos+28)===0 && next<=data.length && crc(payload)===u32(pos+14),err);
      files.set(name,payload);
      pos=next;
    }
    check(files.has('studio.json') && pos+4<=data.length && u32(pos)===0x02014b50 &&
      data.length>=pos+22 && u32(data.length-22)===0x06054b50,err);
    const p=JSON.parse(decoder.decode(files.get('studio.json')));
    p.images=files.has('images.json')?JSON.parse(decoder.decode(files.get('images.json'))):{};
    return validate(p);
  }
  return {pack,open};
})();

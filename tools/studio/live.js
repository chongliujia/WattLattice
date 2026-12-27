// Rust runs on a dedicated worker. Its module and JS are embedded in the page.
const wasm64='/*WASM*/', live=!!wasm64;
const sampleCount=DATA.designs.length;
const maxLocal=24;
const fields=[
  ['width','窗口宽度',1,1000],['height','窗口高度',1,2000],['length','等效路径',1,10000],
  ['np','原边匝数',1,1000],['ns','副边匝数',1,1000],['coil','绕组高度',.1,2000],
  ['tp','原边厚度',.1,1000],['ts','副边厚度',.1,1000],['gap','绕组间距',0,1000],
  ['edge','原边边距',0,1000],['mesh','网格步长',.1,5]
];
const geometryOf=d=>d.config||geometry;
const tag=d=>d.config?'L'+(d.design_id-sampleCount+1):'示例';
const labelOf=d=>(d.config?tag(d)+' · ':'')+gapText(d);
const caseParams=d=>{
  const g=geometryOf(d), [p,s]=g.layers;
  return {width:g.width_mm,height:g.height_mm,length:g.path_mm[0],np:p.turns,ns:-s.turns,
    coil:p.height_mm,tp:p.thickness_mm,ts:s.thickness_mm,gap:d.gap,edge:p.gap_before_mm,mesh:g.mesh_mm};
};

function makeStudy(v){
  for(const [key,label,min,max] of fields){
    if(!Number.isFinite(v[key])||v[key]<min||v[key]>max) throw Error(label+'应在 '+min+' 至 '+max+' 范围内');
    if((key==='np'||key==='ns')&&!Number.isInteger(v[key])) throw Error('匝数必须为整数');
  }
  const occupied=v.edge+v.tp+v.gap+v.ts;
  if(occupied>v.width+1e-10)throw Error('绕组与间距合计 '+fmt(occupied)+' mm，超出窗口宽度 '+fmt(occupied-v.width)+' mm');
  if(v.coil>v.height)throw Error('绕组高度不能超过窗口高度');
  const layer=(turns,thickness_mm,gap_before_mm)=>({turns,thickness_mm,gap_before_mm,
    height_mm:v.coil,bottom_mm:(v.height-v.coil)/2});
  return {schema:'wl.window.v1',width_mm:v.width,height_mm:v.height,path_mm:[v.length,0,0],
    mesh_mm:v.mesh,secondary_offsets_mm:[0],
    layers:[layer(v.np,v.tp,v.edge),layer(-v.ns,v.ts,v.gap)],dab:geometry.dab};
}

function workerMain(){
  let instance;
  self.onmessage=async ({data})=>{
    try{
      if(!instance){
        const binary=Uint8Array.from(atob(data.module),c=>c.charCodeAt(0));
        instance=(await WebAssembly.instantiate(binary)).instance;
      }
      const api=instance.exports;
      const input=new TextEncoder().encode(JSON.stringify(data.config));
      const ptr=api.wl_studio_reserve(input.length);
      if(!ptr)throw Error('输入长度超出限制');
      new Uint8Array(api.memory.buffer,ptr,input.length).set(input);
      const length=api.wl_studio_solve(),output=api.wl_studio_output();
      const result=new TextDecoder().decode(new Uint8Array(api.memory.buffer,output,length));
      self.postMessage(JSON.parse(result));
    }catch(error){self.postMessage({error:error.message})}
  };
}

let worker, busy=false, draft=null;
function compute(config,id){
  return new Promise((resolve,reject)=>{
    const first=!worker;
    if(first){
      const url=URL.createObjectURL(new Blob(['('+workerMain.toString()+')()'],{type:'text/javascript'}));
      worker=new Worker(url);
      URL.revokeObjectURL(url);
    }
    const stop=msg=>{
      clearTimeout(timeout);
      worker.terminate();worker=null;reject(Error(msg));
    };
    const timeout=setTimeout(()=>stop('求解超时，请增大网格步长'),30000);
    worker.onerror=e=>stop(e.message||'浏览器无法启动 WebAssembly 求解线程');
    worker.onmessage=({data})=>{
      clearTimeout(timeout);
      if(data.error)return stop(data.error.includes('mesh exceeds')?'网格超出带状求解器的计算预算，请增大网格步长。':data.error);
      resolve({...data,design_id:id,gap:config.layers[1].gap_before_mm,offset_mm:0,config});
    };
    worker.postMessage({module:first?wasm64:null,config});
  });
}

async function whileSolving(task){
  if(busy)return;
  busy=true;
  modal('Rust FEM 正在求解','<p>计算粗细网格、漏感与 DAB 工作点…</p><progress></progress>');
  const close=dialog.querySelector('button');
  close.hidden=true;
  dialog.oncancel=e=>e.preventDefault();
  try{await task();dialog.close()}
  catch(e){
    logs.push('求解未完成 · '+e.message);
    modal('未更新计算结果','<p id="solveError"></p>');
    $('#solveError').textContent=e.message;
  }finally{busy=false;close.hidden=false;dialog.oncancel=null}
}
function runLive(){
  let config;
  try{config=makeStudy(view==='design'?draft:caseParams(current()))}
  catch(e){toast(e.message);return}
  const existing=designs.findIndex(d=>d.config&&JSON.stringify(d.config)===JSON.stringify(config));
  if(existing===-1&&designs.length>=sampleCount+maxLocal)return toast('本工程已存 24 个自定义方案，请保存后新建工程。');
  const id=existing<0?designs.length:existing;
  return whileSolving(async()=>{
    const start=performance.now();
    const result=await compute(config,id);
    const elapsed=Math.round(performance.now()-start);
    designs[id]=result;
    const msg=tag(result)+' · '+(result.field.length*2).toLocaleString('en-US')+' 单元 · '+elapsed+' ms · '+status[result.status];
    logs.push('Rust FEM · '+msg);
    draft=null;view=selected='field';bottom=true;dock='wave';
    change(id);
    toast(msg);
  });
}

function paramEditor(){
  $('#toast').hidden=true;
  if(!draft)draft=caseParams(current());
  const inputs=fields.map(([key,label,min,max])=>{
    const turns=key==='np'||key==='ns';
    return `<label class="inputRow"><span>${label}</span>
      <input data-param="${key}" type="number" aria-label="${label}" min="${min}" max="${max}" step="${turns?1:'any'}" value="${draft[key]??''}">
      <small>${turns?'匝':'mm'}</small></label>`;
  });
  show('#view',`<div class="builder">
    <div class="line sectionHead"><h2>参数化建模</h2><div class="tools">
    ${button('loadCurrent','载入当前','rotate-ccw')+button('inputJson','导出算例','file-down')+button('run','运行求解','play','primary')}</div></div>
    <div class="draft" id="drawing"></div>
    <div class="editor">
      <div class="editLine" id="check" role="status"></div>
      <div class="editGrid">
        <div><b>磁芯窗口</b>${inputs.slice(0,3).join('')+inputs[9]}</div>
        <div><b>绕组</b>${inputs[3]+inputs[4]+inputs[6]+inputs[7]}</div>
        <div><b>截面与网格</b>${inputs[5]+inputs[8]+inputs[10]}<small>两层绕组沿高度方向居中</small></div>
      </div>
    </div>
  </div>`);
  function preview(){
    let issue='';
    try{
      const config=makeStudy(draft);
      show('#drawing',windingDrawing({config,gap:draft.gap}));
      show('#check',icon('circle-check',15)+'几何预览　·　剩余宽度 '+fmt(draft.width-draft.tp-draft.ts-draft.gap-draft.edge)+' mm　·　变比 '+fmt(draft.np/draft.ns,3)+'　·　求解后更新结果');
    }catch(e){issue=e.message;show('#drawing','');$('#check').textContent=issue}
    $('#check').classList.toggle('warn',!!issue);
    for(const b of document.querySelectorAll('.builder [data-act=run],.builder [data-act=inputJson]'))b.disabled=!!issue;
  }
  $('.editGrid').oninput=e=>{draft[e.target.dataset.param]=e.target.valueAsNumber;preview()};
  $('.editGrid').onkeydown=e=>{if(e.key==='Enter'||e.key==='F5'){e.preventDefault();runLive()}};
  preview();
}

function exportInput(){
  try{
    const config=makeStudy(view==='design'?draft:caseParams(current()));
    download('wl-window.json',JSON.stringify(config,null,2),'application/json');
  }catch(e){toast(e.message)}
}

function selectDesigns(ref){
  const active=ref?baseIndex:index;
  return `<select aria-label="${ref?'基准间距':'绕组间距'}" ${ref?'data-base':'data-gap'}>${designs.map((d,i)=>`<option value="${i}" ${active===i?'selected':''}>${labelOf(d)}</option>`).join('')}</select>`;
}

// Save only input parameters. Never accept solver outputs from a project file.
function projectPayload(){
  return {schema:live?'wl.studio.v2':'wl.studio.v1',
    gap_mm:current().gap,base_mm:baseline().gap,view,fs,exploded,grid,dimensions,meshLines,
    active:index,reference:baseIndex,studies:designs.slice(sampleCount).map(caseParams),
    draft:view==='design'?draft:null};
}
async function openProject(p){
  const modern=p.schema==='wl.studio.v2';
  const classic=p.schema==='wl.studio.v1';
  if(modern&&!live)return toast('此工程包含自定义计算，请使用实时求解版打开');
  if((!classic&&!modern)||!documents.includes(p.view)||![12,14,16].includes(p.fs))throw Error();
  const i=modern?p.active:designs.slice(0,sampleCount).findIndex(d=>d.gap===p.gap_mm);
  const base=modern?p.reference:p.base_mm===undefined?3:designs.slice(0,sampleCount).findIndex(d=>d.gap===p.base_mm);
  const cases=modern?p.studies:[];
  if(!Array.isArray(cases)||cases.length>maxLocal||![i,base].every(k=>Number.isInteger(k)&&k>=0&&k<sampleCount+cases.length))throw Error();
  const configs=cases.map(makeStudy);
  let pending=null;
  if(p.view==='design'&&p.draft){
    makeStudy(p.draft);
    pending=Object.fromEntries(fields.map(([k])=>[k,p.draft[k]]));
  }
  const restore=async()=>{
    const computed=[];
    for(const cfg of configs)computed.push(await compute(cfg,sampleCount+computed.length));
    designs.splice(sampleCount,designs.length,...computed);
    baseIndex=base;meshLines=!!p.meshLines;dimensions=p.dimensions!==false;
    bottom=true;dock='wave';draft=pending;
    undo=[];redo=[];index=i;view=p.view;fs=p.fs;exploded=!!p.exploded;grid=!!p.grid;hidden={};
    selected=view==='model'?'transformer':view==='section'?'secondary':view;
    render();toast(computed.length?'工程已打开，已重新求解 '+computed.length+' 个方案':'已打开示例工程');
  };
  if(modern)await whileSolving(restore);else await restore();
}

function exportFlux(d){
  const nx=d.x_mm?d.x_mm.length-1:44;
  const rows=['design_id,x0_mm,x1_mm,y0_mm,y1_mm,cell_rms_B_uT_at_1A'];
  const x=i=>d.x_mm?d.x_mm[i]:i*.5, y=i=>d.y_mm?d.y_mm[i]:i*.5;
  d.field.forEach((v,i)=>{
    const a=i%nx,b=Math.floor(i/nx);
    rows.push([d.design_id,x(a),x(a+1),y(b),y(b+1),v].join(','));
  });
  download('MFT-field-'+d.design_id+'.csv',rows.join('\r\n'),'text/csv');
}

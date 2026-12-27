const $=selector=>document.querySelector(selector);
const show=(selector,markup)=>{$(selector).innerHTML=markup};
const icon=(name,size=16)=>`<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${ICONS[name]}</svg>`;
const button=(act,label,symbol,cls='',tip=label,size=16,extra='')=>`<button class="${cls}" data-act="${act}" title="${tip}" aria-label="${tip}" ${extra}>${symbol?icon(symbol,size):''}${label}</button>`;
const tool=(act,symbol,tip,cls='')=>button(act,'',symbol,cls,tip);
const clamp=(v,min,max)=>Math.min(max,Math.max(min,v));
const fmt=(v,d=2)=>v==null?'—':v.toFixed(d);
const status={PASS:'满足峰值约束',PEAK_LIMIT:'峰值电流超限',NO_PHASE_BRACKET:'目标功率不可达'};
const designs=DATA.designs, current=()=>designs[index];
let index=2, baseIndex=3, tab='主页', view='model', dock='wave', selected='transformer', fs=14, collapsed=false;
let angle=.49,elevation=.33,zoom=1,exploded=false,grid=true,hidden={};
let undo=[], redo=[], folded=new Set(), historyLines=[], logs=['已加载 7 组绕组间距、324 个 DAB 工况和 2 台文献样机。'];
const small=matchMedia('(max-width:970px)');
let left=!small.matches, right=left, bottom=true;
const actions={
  new:['新建','file-plus-2'],open:['打开','folder-open'],save:['保存','save','green'],
  undo:['撤销','undo-2'],redo:['重做','redo-2'],search:['查找命令','search'],
  core:['磁芯','magnet'],primary:['原边绕组','layers','copper'],secondary:['副边绕组','layers-2','copper'],base:['绝缘层','layers-3'],
  transformer:['变压器','box'],gap:['绕组间距','unfold-horizontal','copper'],conditions:['工况设置','sliders-horizontal'],
  mesh:['网格','grid-3x3'],run:['回放仿真','play','run'],logs:['求解日志','logs'],console:['命令窗口','square-terminal'],
  model:['三维模型','box'],field:['磁场分布','waypoints','green'],wave:['电流波形','activity','green'],
  section:['绕组截面','vector-square','copper'],compare:['方案对比','split','green'],
  pairCsv:['对比结果 CSV','table-2'],svg:['导出截面 SVG','file-down'],
  scan:['参数扫描','chart-column','purple'],ref:['样机对照','list-checks'],sweep:['DAB 扫描','table-2','purple'],
  export:['导出数据','file-down'],font:['界面字号','type'],layout:['布局','layout-panel-left'],reset:['恢复默认布局','panels-top-left'],
  left:['工程浏览器','panel-left'],right:['属性检查器','panel-right'],bottom:['底部面板','panel-bottom'],
  explode:['分解视图','split'],grid:['参考网格','grid-2x2'],fit:['重置视角','focus'],
  help:['操作指南','book-open'],keys:['快捷键','keyboard'],about:['关于','info'],assistant:['设计助手','sparkles','purple'],
  csv:['绕组扫描表 CSV','table-2'],trace:['原边电流 CSV','activity'],dabCsv:['DAB 工况表 CSV','file-spreadsheet'],
  font12:['紧凑　12 px','type'],font14:['标准　14 px','type'],font16:['大字　16 px','type']
};
const ribbons={
  主页:[['文件','new','open','save'],['磁件建模','core','primary','secondary','gap'],['仿真','mesh','conditions','run'],['结果分析','field','wave','scan','compare'],['工作区','export','layout','font']],
  磁件设计:[['中频变压器','transformer','core','primary','secondary','base','gap'],['结构查看','model','section','explode','grid','fit'],['检查','mesh','field','scan','compare']],
  仿真:[['DAB 变换器','conditions','gap','mesh'],['离线结果','run','logs','wave','field'],['批量工况','scan','compare','sweep','export']],
  分析:[['磁场与电路','field','wave','scan','compare','sweep'],['实验室','ref'],['数据集','csv','trace','dabCsv']],
  视图:[['停靠面板','left','right','bottom','console'],['显示','font','reset'],['模型','model','grid','explode','fit']],
  帮助:[['入门','help','keys','about'],['查找','search','assistant']]
};
if(live){
  document.body.classList.add('solver');
  actions.design=['参数建模','sliders-horizontal','green'];
  actions.inputJson=['导出算例 JSON','file-cog'];
  actions.fieldCsv=['漏磁场 CSV','grid-3x3'];
  ribbons.仿真[1][0]='本地求解';
  actions.run[0]='运行求解';
  ribbons.主页[1].splice(1,1,'design');
  ribbons.磁件设计[0].splice(1,1,'design');
  ribbons.仿真[0].splice(1,0,'design');
  ribbons.分析[2].push('inputJson');
}
const menus={fileMenu:['new','open','save','export','about'],layout:['left','right','bottom','reset'],font:['font12','font14','font16'],export:['csv','trace','dabCsv','pairCsv','svg']};
if(live)menus.export.unshift('inputJson','fieldCsv');
const shortcuts={new:'⌘ N',open:'⌘ O',save:'⌘ S',search:'⌘ K',undo:'⌘ Z',redo:'⇧ ⌘ Z',run:'F5',help:'F1'};
const tick=act=>({left,right,bottom,grid,explode:exploded,['font'+fs]:true})[act];
function actionButton(id,menu=false){
  const [label,symbol,color='']=actions[id];
  const suffix=!menu&&menus[id]?'<i class="drop"></i>':menu?(tick(id)?'<span class="push">✓</span>':shortcuts[id]?`<kbd>${shortcuts[id]}</kbd>`:''):'';
  return button(id,label+suffix,symbol,menu?'':color,label,menu?16:24,id==='trace'&&!current().trace.length?'disabled':'');
}
function ribbon(){
  $('.search').innerHTML=icon('search',15)+'查找命令 <kbd>⌘ K</kbd>';
  show('#quick',tool('save','save','保存工程')+button('undo','','undo-2','','撤销间距修改',16,undo.length?'':'disabled')+button('redo','','redo-2','','重做间距修改',16,redo.length?'':'disabled'));
  show('#prefs',tool('font','settings','字号设置')+tool('help','circle-help','操作指南'));
  show('#tabs',button('fileMenu','文件'+icon('chevron-down',13),null,'','文件菜单')+Object.keys(ribbons).map(t=>button('tab:'+t,t,null,t===tab?'active':'')).join('')+
    button('assistant','设计助手','sparkles','push assistant')+tool('collapse',collapsed?'chevron-down':'chevron-up',collapsed?'展开功能区':'收起功能区'));
  $('#ribbon').hidden=collapsed;
  show('#ribbon',ribbons[tab].map(([group,...ids])=>`<div class="group">${ids.map(id=>actionButton(id)).join('')}<label>${group}</label></div>`).join(''));
}
function tree(){
  show('#leftTools',tool('fold','list-tree','展开或折叠工程树')+tool('left','panel-left-close','隐藏工程浏览器'));
  show('#rightTools',tool('right','x','隐藏属性检查器'));
  function row(id,label,symbol,level=0,children='',part=false,color=''){
    const open=!folded.has(id);
    const prefix=children?tool('fold:'+id,open?'chevron-down':'chevron-right',open?'折叠':'展开','toggle'):'<i style="width:22px"></i>';
    return `<div class="item ${selected===id?'active':''}" style="padding-left:${6+level*16}px">
      ${prefix}<button class="node ${color}" data-act="${id}">${icon(symbol,17)}<span>${label}</span></button>
      ${part?tool('hide:'+id,hidden[id]?'eye-off':'eye',hidden[id]?'显示部件':'隐藏部件','vis'):''}</div>${open?children:''}`;
  }
  const parts=['core','primary','secondary','base'].map(id=>row(id,...actions[id].slice(0,2),2,'',true,actions[id][2])).join('');
  const children=row('transformer','中频变压器','box',1,parts)+
    row('conditions','DAB 变换器','circuit-board',1,row('gap','工况与间距','sliders-horizontal',2))+
    row('results','仿真结果','folder-open',1,['field','wave','scan','compare'].map(id=>row(id,...actions[id].slice(0,2),2,'',false,'green')).join(''))+
    row('ref','样机对照','database',1);
  show('#tree',row('model','MFT-100kW','folder-root',0,children));
  show('#variables',table(['变量','值','单位'],[['V_in','800','V'],['V_out','320','V'],['f_sw','50','kHz'],['P_ref','100','kW'],['L_lk',fmt(current().leakage_uh,3),'µH'],['I_max','260','A']]));
}
function table(headers,rows){
  const cells=(r,t)=>'<tr>'+r.map(v=>`<${t}>${v}</${t}>`).join('')+'</tr>';
  return `<table><thead>${cells(headers,'th')}</thead><tbody>${rows.map(r=>cells(r,'td')).join('')}</tbody></table>`;
}
const cell=(name,value,unit='')=>`<div class="cell"><span>${name}</span><span class="val">${value}${unit?`<small>${unit}</small>`:''}</span></div>`;
const group=(title,body)=>`<details open><summary>${icon('chevron-down',14)}${title}</summary>${body}</details>`;
const gapSelect=(ref=false)=>selectDesigns(ref);
const operating=()=>cell('输入电压',800,'V')+cell('输出电压',320,'V')+cell('开关频率',50,'kHz')+cell('目标功率',100,'kW')+cell('峰值上限',260,'A');
function inspector(){
  const d=current(), ok=d.status==='PASS',g=geometryOf(d),[p,s]=g.layers;
  const parts={
    core:cell('窗口宽度',g.width_mm,'mm')+cell('窗口高度',g.height_mm,'mm')+cell('边界模型','理想高磁导'),
    primary:cell('匝数',Math.abs(p.turns))+cell('绕组厚度',p.thickness_mm,'mm')+cell('绕组高度',p.height_mm,'mm'),
    secondary:cell('匝数',Math.abs(s.turns))+cell('绕组厚度',s.thickness_mm,'mm')+cell('绕组高度',s.height_mm,'mm'),
    base:cell('层间距离',+fmt(d.gap,5),'mm')+cell('耐压校核','未建模')
  };
  const obj=Object.hasOwn(parts,selected)?selected:'transformer';
  const title=obj==='transformer'?'中频变压器':actions[obj][0];
  const closed=Array.from(document.querySelectorAll('#inspector details:not([open])'),el=>el.querySelector('summary').textContent);
  show('#inspector',`<div class="heading">${icon(actions[obj][1],20)}${title}</div>`+
    group(view==='design'?'已求解结构 · '+tag(d):'结构参数', (parts[obj]||cell('原边匝数',p.turns,'匝')+cell('副边匝数',-s.turns,'匝')+cell('变比',+fmt(d.ratio,4)+' ∶ 1'))+
      cell(live?'当前方案':'绕组间距',gapSelect())+
      (live?`<div class="liveControls">${button('design','参数建模','pencil')+button('inputJson','导出算例','file-down')}</div>`:
      `<div class="range"><input aria-label="间距档位" type="range" min="0" max="6" step="1" value="${index}"><div class="line"><small>0.5 mm</small><small>5.0 mm</small></div></div>`))+
    group('DAB 工况',operating())+
    group(view==='design'?'已有结果 · '+tag(d):'仿真结果',cell('漏感',fmt(d.leakage_uh,3),'µH')+cell('移相角',fmt(d.phase_deg),'°')+cell('原边峰值电流',fmt(d.peak_a),'A')+cell('原边有效电流',fmt(d.rms_a),'A')+
    `<div class="result ${ok?'':'warn'}">${icon(ok?'circle-check':'triangle-alert')}${status[d.status]}${ok?' · 裕量 '+fmt(260-d.peak_a,1)+' A':''}</div>`));
  document.querySelectorAll('#inspector details').forEach(el=>el.open=!closed.includes(el.querySelector('summary').textContent));
}

function renderModel(){
  if($('#model'))show('#model',modelView(angle,elevation,current().gap,hidden,exploded,zoom,geometryOf(current()).layers));
}
function scene(){
  show('#view',`<div class="scene">
    <div class="floor" ${grid?'':'hidden'}></div><div id="model" title="拖动旋转 · 滚轮缩放"></div>
    <div class="viewname"><b>中频变压器</b>　/　${current().config?'结构示意 · 尺寸见截面':'结构示意'}</div>
    <div class="toolbar">${tool('minus','zoom-out','缩小')+tool('plus','zoom-in','放大')+tool('fit','focus','重置视角')+tool('explode','split','分解视图',exploded?'active':'')+tool('grid','grid-2x2','参考网格',grid?'active':'')}</div>
    <svg class="axis" width="92" height="82" viewBox="0 0 92 82" fill="none" stroke-width="2.3" stroke-linecap="round">
    <path d="M37 48V15m-3 5 3-5 3 5" stroke="#367fbb"/><path d="M37 48l36 12-6-5m6 5-8 1" stroke="#ce5a41"/><path d="M37 48 11 65l4-7m-4 7 8-1" stroke="#128564"/>
    <circle cx="37" cy="48" r="3" fill="#485e6d"/><g font-family="Arial" font-size="12"><text x="33" y="11" fill="#28699e">Z</text><text x="78" y="65" fill="#bf4732">X</text><text x="3" y="77" fill="#107653">Y</text></g></svg>
    <div class="key"><span style="--c:#454f59">磁芯</span><span style="--c:#c05e26">原边绕组</span><span style="--c:#e9a03d">副边绕组</span></div>
  </div>`);
  renderModel();
  let drag;
  const surface=$('#model');
  surface.onpointerdown=e=>{surface.setPointerCapture(e.pointerId);drag=[e.clientX,e.clientY,angle,elevation]};
  surface.onlostpointercapture=()=>drag=null;
  surface.onpointermove=e=>{
    if(!drag)return;
    angle=clamp(drag[2]+(e.clientX-drag[0])*.007,.06,1.49);
    elevation=clamp(drag[3]+(e.clientY-drag[1])*.005,.04,1.15);
    renderModel();
  };
  surface.onwheel=e=>{e.preventDefault();zoom=clamp(zoom*Math.exp(-e.deltaY*.002),.4,2.8);renderModel()};
}
const sampleScale=Math.ceil(Math.max(...designs.map(d=>Math.max(...d.field))));
function fieldScale(...list) {
  return Math.ceil(list.reduce((max,d)=>d.field.reduce((a,b)=>Math.max(a,b),max),sampleScale));
}
function field(){
  const d=current(), g=geometryOf(d), maxB=fieldScale(d);
  const count=d.field.length*2;
  const coarse=d.coarse_elements??(2*100*(2+6+Math.ceil(d.gap)+6+Math.ceil(8-d.gap)));
  show('#view',`<div class="scroller liveField"><div class="line"><h2>窗口漏磁场 |B|</h2>
    <div class="tools">${live?button('design','编辑参数','pencil')+button('fieldCsv','磁场 CSV','download'):''}${gapSelect()}</div></div>
    <small>${d.config?'Rust FEM · '+tag(d):'预计算示例'}　·　原边 1 A　·　安匝平衡　·　间距 ${gapText(d)}</small>
    <canvas width="1200" height="264" aria-label="窗口漏磁场分布"></canvas>
    <div class="line"><small>0 µT</small><div class="scale"></div><small>${maxB} µT</small></div>
    <p>横向为绕组高度方向 ${g.height_mm} mm，纵向为窗口宽度方向 ${g.width_mm} mm。白框标出原边 P 和副边 S。</p>
    ${table(['最大网格步长','三角形单元','漏感 (µH)'],[[2*g.mesh_mm+' mm',coarse.toLocaleString('en-US'),fmt(d.coarse_uh,4)],[g.mesh_mm+' mm',count.toLocaleString('en-US'),fmt(d.leakage_uh,4)]])}
    ${d.config?`<p>网格加密前后相差 ${fmt(Math.abs(1-d.coarse_uh/d.leakage_uh)*100,3)}%　·　能量校核相对误差 ${d.energy_error.toExponential(2)}</p>`:''}</div>`);
  paintField($('#view canvas'),d,maxB);
}
function paintField(canvas,d,maxB){
  const g=geometryOf(d), [p,s]=g.layers;
  const nx=d.x_mm?d.x_mm.length-1:44;
  const ny=d.y_mm?d.y_mm.length-1:200;
  if(canvas.closest('.liveField'))canvas.height=clamp(Math.round(canvas.width*g.width_mm/g.height_mm),30,2048);
  const ctx=canvas.getContext('2d'), colors=[[20,43,70],[28,130,161],[71,202,182],[255,220,117]];
  // Preserve actual cell boundaries. The winding interfaces split the mesh
  // into non-uniform intervals even if the maximum step is the same.
  const h=canvas.height,w=canvas.width, scaleX=w/g.height_mm,scaleY=h/g.width_mm;
  const px=Array.from({length:ny+1},(_,i)=>Math.round(d.y_mm?d.y_mm[i]*scaleX:i*w/ny));
  const py=Array.from({length:nx+1},(_,i)=>Math.round(d.x_mm?d.x_mm[i]*scaleY:i*h/nx));
  d.field.forEach((v,i)=>{
    const u=v/maxB*3,k=Math.min(2,Math.floor(u)),a=Math.floor(i/nx),b=i%nx;
    ctx.fillStyle='rgb('+colors[k].map((c,j)=>Math.round(c+(colors[k+1][j]-c)*(u-k))).join(',')+')';
    ctx.fillRect(px[a],py[b],px[a+1]-px[a],py[b+1]-py[b]);
  });
  for(const [layer,start,name] of [[p,p.gap_before_mm,'P'],[s,p.gap_before_mm+p.thickness_mm+d.gap,'S']]){
    const x=layer.bottom_mm*scaleX,y=start*scaleY;
    ctx.lineWidth=2;ctx.strokeStyle='white';ctx.strokeRect(x,y,layer.height_mm*scaleX,layer.thickness_mm*scaleY);
    const size=Math.min(48,layer.thickness_mm*scaleY*.85,layer.height_mm*scaleX*.8);
    if(size<12)continue;
    ctx.fillStyle='#164358';ctx.fillRect(x+6,y+3,size,size);
    ctx.fillStyle='white';ctx.font='bold '+size*.6+'px Arial';ctx.fillText(name,x+6+size*.27,y+3+size*.75);
  }
}
const documents=['model','section','field','scan','compare','ref','sweep'];
if(live)documents.splice(1,0,'design');
function documentPane(){
  show('#docs',documents.map(id=>button(id,...actions[id].slice(0,2),view===id?'active':'')).join(''));
  const docs=$('#docs'),active=$('#docs .active');
  if(active.offsetLeft<docs.scrollLeft || active.offsetLeft+active.offsetWidth>docs.scrollLeft+docs.clientWidth)
    docs.scrollLeft=active.offsetLeft-(docs.clientWidth-active.offsetWidth)/2;
  if(view==='design')paramEditor();
  if(view==='model')scene();
  if(view==='section')crossSection();
  if(view==='compare')comparison();
  if(view==='field')field();
  if(view==='scan'){
    show('#view',`<div class="scroller"><div class="line"><h2>绕组间距扫描</h2>${button('csv','导出 CSV','download')}</div>
      <small>选择间距切换当前方案 B，或指定一行作为对比基准 A</small>
      ${table(['间距 (mm)','漏感 (µH)','移相 (°)','峰值 (A)','有效值 (A)','状态','基准'],designs.map((d,i)=>[button('pick:'+i,(d.config?tag(d)+' · ':'')+(+fmt(d.gap,5)),null,i===index?'primary':'pick'),fmt(d.leakage_uh,3),fmt(d.phase_deg),fmt(d.peak_a),fmt(d.rms_a),`<span class="${d.status==='PASS'?'pass':'fail'}">${status[d.status]}</span>`,button('base:'+i,i===baseIndex?'对比 A':'设为 A',null,'pick')]))}</div>`);
  }
  if(view==='ref'){
    const r=DATA.reference;
    show('#view',`<div class="scroller"><h2>50 kW 文献样机对照</h2>
      <p>高压侧短路，低压侧测量，频率范围 1–10 kHz。下表漏感单位为 µH。</p>
      ${table(['磁芯','文献实测','文献 3D FEM','本地 2D 分段','相对实测'],[['铁氧体',r.ferrite],['纳米晶',r.nano]].map(([name,v])=>[name,fmt(v.measured_uh),fmt(v.fem_3d_uh),fmt(v.leakage_uh,3),fmt((v.leakage_uh/v.measured_uh-1)*100)+'%']))}
      <p>这是独立的文献复算。端部建模仍有偏差，不能据此推断当前 100 kW 设计的精度。</p>
      <a target="_blank" rel="noopener noreferrer" href="https://doi.org/${r.doi}">DOI ${r.doi} ↗</a></div>`);
  }
  if(view==='sweep'){
    show('#view',`<div class="scroller"><div class="line"><h2>DAB 独立工况扫描</h2>${button('dabCsv','全部导出','download')}</div>
      <div class="line"><select aria-label="工况筛选" id="filter"><option value="">全部状态</option>${Object.entries(status).map(([k,v])=>`<option value="${k}">${v}</option>`).join('')}</select><small id="count"></small></div><div id="rows"></div></div>`);
    const update=()=>{
      const list=DATA.sweep.filter(r=>!$('#filter').value||r.status===$('#filter').value);
      $('#count').textContent=list.length+' / '+DATA.sweep.length+' 个工况';
      show('#rows',table(['工况','电感 (µH)','目标 (kW)','移相 (°)','峰值 (A)','状态'],list.map(r=>[r.case_id,fmt(r.Lactual_uH),r.target_kW,fmt(r.phase_deg),fmt(r.Ipk_A),status[r.status]])));
    };
    $('#filter').onchange=update;update();
  }
}
function wave(){
  const d=current();
  const pair=view==='compare',a=baseline();
  if(!d.trace.length&&(!pair||!a.trace.length)){
    show('#plot',`<div class="center">移相 90° 时仅达到 ${fmt(d.p90_w/1000)} kW，无目标工作点波形。${button('scan','查看其他间距','chart-column')}</div>`);
    return;
  }
  const legend=pair?[a,d].map((v,i)=>`<span><i class="${i?'':'refLine'}"></i>${i?'B':'A'} · ${v.trace.length?labelOf(v):'无波形'}</span>`).join(''):'<span><i></i>'+(view==='design'?'已求解 · '+labelOf(d)+' · ':'')+'原边电流 (A)</span>';
  show('#plot',`<div class="legend">${legend}<span><i class="dashed"></i>峰值限值 ±260 A</span><span class="push" id="readout"></span></div><div class="graph"></div>`);
  drawGraph();
}
function drawGraph(){
  const g=$('.graph'),d=current();
  if(!g||!g.clientWidth)return;
  const w=g.clientWidth,h=g.clientHeight;
  const cap=Math.ceil(Math.max(300,d.peak_a||0,view==='compare'?baseline().peak_a||0:0)/100)*100;
  const x=t=>49+(w-76)*t/20, y=i=>13+(h-42)*(cap-i)/(2*cap);
  const ticks=[cap,cap/2,0,-cap/2,-cap],time=[0,4,8,12,16,20];
  const pair=view==='compare',a=baseline();
  const points=v=>v.trace.map(([t,i])=>fmt(x(t))+','+fmt(y(i))).join(' ');
  const read=()=>$('#readout').textContent=pair?'峰值 A '+fmt(a.peak_a)+' A　B '+fmt(d.peak_a)+' A':'峰值 '+fmt(d.peak_a)+' A　有效值 '+fmt(d.rms_a)+' A';
  read();
  g.innerHTML=`<svg viewBox="0 0 ${w} ${h}" font-size="${fs-2}" fill="#536677" font-family="Menlo,monospace">
    ${ticks.map(v=>`<path stroke="${v?'#e1e8ee':'#acbbc4'}" d="M49 ${y(v)}H${w-27}"/><text x="41" y="${y(v)+4}" text-anchor="end">${v}</text>`).join('')}
    ${time.map(t=>`<path stroke="#e1e8ee" d="M${x(t)} 13V${y(-cap)}"/><text x="${x(t)}" y="${h-9}" text-anchor="middle">${t}${t===20?' µs':''}</text>`).join('')}
    <path d="M49 ${y(260)}H${w-27}M49 ${y(-260)}H${w-27}" stroke="#ce714d" stroke-dasharray="6 4" fill="none"/>
    ${d.trace.length?`<polyline points="${points(d)}" fill="none" stroke="#007e70" stroke-width="2.3"/>`:''}
    ${pair&&a.trace.length?`<polyline points="${points(a)}" fill="none" stroke="#6754bc" stroke-dasharray="6 4" stroke-width="2"/>`:''}
    <circle id="marker" r="4" fill="#007763" visibility="hidden"/></svg>`;
  g.onpointermove=e=>{
    const t=clamp(20*(e.clientX-g.getBoundingClientRect().left-49)/(w-76),0,20);
    const i=atTime(d.trace,t)??atTime(a.trace,t);
    $('#marker').setAttribute('cx',x(t));$('#marker').setAttribute('cy',y(i));$('#marker').setAttribute('visibility','visible');
    $('#marker').setAttribute('fill',d.trace.length?'#007763':'#6754bc');
    $('#readout').textContent=fmt(t,3)+' µs　'+(pair?'A '+fmt(atTime(a.trace,t))+' A　B '+fmt(atTime(d.trace,t)):fmt(i))+' A';
  };
  g.onpointerleave=()=>{$('#marker')?.setAttribute('visibility','hidden');if($('#readout'))read()};
}
function dockPane(){
  show('#dockTabs',['wave','console','logs'].map(id=>button(id,...actions[id].slice(0,2),dock===id?'active':'')).join('')+
    tool('bottom','x','关闭底部面板','push'));
  if(dock==='wave')return wave();
  show('#plot','<div class="console"></div>'+(dock==='console'?'<label class="cmd">❯❯ <input placeholder="输入 help 查看命令" aria-label="命令输入" autocomplete="off"></label>':''));
  const output=$('.console');
  output.textContent=(dock==='logs'?logs:['WattLattice · 离线命令窗口',...historyLines]).join('\n');
  output.scrollTop=output.scrollHeight;
  if(dock==='console')$('.cmd input').onkeydown=e=>{
    if(e.key!=='Enter')return;
    const input=e.target.value.trim(), [cmd,arg]=input.split(/\s+/);
    historyLines.push('>> '+input);
    if(cmd==='clear')historyLines=[];
    else if(cmd==='help')historyLines.push('gap <mm>  ·  run  ·  model  ·  section  ·  field  ·  scan  ·  compare  ·  wave  ·  clear');
    else if(cmd==='gap'&&designs.some(d=>d.gap===Number(arg)))change(designs.findIndex(d=>d.gap===Number(arg)));
    else if(['model','section','field','scan','compare','wave','run'].includes(cmd))act(cmd);
    else historyLines.push('命令或间距无效。可选间距 '+designs.map(d=>d.gap).join(' / ')+' mm');
    if(dock==='console'){dockPane();$('.cmd input').focus()}
  };
}

const root=document.documentElement,dialog=$('dialog');
function layout(){
  root.style.setProperty('--fs',fs+'px');
  document.body.classList.toggle('large',fs===16);
  const main=$('main');
  main.classList.toggle('noLeft',!left);main.classList.toggle('noRight',!right);
  $('#dock').hidden=$('#split').hidden=!bottom;
  show('footer',`<span class="ok">${icon('circle-check',15)}就绪</span><span>${live?(current().config?'Rust 本地求解 · '+tag(current()):'示例 · 求解器可用'):'离线回放'}</span><span class="detail">2D FEM　·　${(current().field.length*2).toLocaleString('en-US')} 单元</span>
    <span class="detail">DAB　·　50 kHz</span><span class="push">${button('font',fs+' px','type','', '界面字号',15)}
    ${['left','bottom','right'].map(id=>tool(id,actions[id][1],actions[id][0],tick(id)?'on':'')).join('')}</span>`);
}
function render(){
  layout();ribbon();tree();documentPane();inspector();dockPane();
}
function change(i,base=baseIndex,record=true){
  if(!designs[i]||!designs[base])return;
  if(index===i&&baseIndex===base){render();return}
  if(record){undo.push([index,baseIndex]);redo=[]}
  if(view==='design'&&i!==index)draft=null;
  baseIndex=base;
  index=i;
  logs.push('当前 '+labelOf(current())+'，基准 '+labelOf(baseline())+'，'+status[current().status]);
  render();
}
function popup(id,anchor){
  const fly=$('#fly'), rect=anchor.getBoundingClientRect();
  show('#fly',menus[id].map(a=>actionButton(a,true)).join(''));
  fly.hidden=false;fly.dataset.menu=id;
  fly.style.left=clamp(rect.left,5,innerWidth-fly.offsetWidth-6)+'px';
  fly.style.top=(rect.bottom+fly.offsetHeight<innerHeight?rect.bottom+2:Math.max(4,rect.top-fly.offsetHeight-2))+'px';
  if(anchor.matches(':focus-visible'))fly.querySelector('button').focus({preventScroll:true});
}
function modal(title,body){
  $('dialog h2').textContent=title;show('#modal',body);
  if(!dialog.open)dialog.showModal();
}
let timer;
function toast(msg){
  clearTimeout(timer);$('#toast').textContent=msg;$('#toast').hidden=false;
  timer=setTimeout(()=>$('#toast').hidden=true,2600);
}
function download(name,body,type){
  const url=URL.createObjectURL(new Blob([body],{type})),a=document.createElement('a');
  a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),5000);
}
function csv(id){
  const d=current();
  if(id==='trace'&&!d.trace.length)return toast('该间距没有目标工作点波形');
  const items=id==='trace'?d.trace.map(([time_us,primary_a])=>({time_us,primary_a})):
    id==='csv'?designs.map(d=>({design_id:d.design_id,...caseParams(d),gap_mm:d.gap,offset_mm:d.offset_mm,
      leakage_uh:d.leakage_uh,coarse_uh:d.coarse_uh,ratio:d.ratio,series_uh:d.series_uh,status:d.status,phase_deg:d.phase_deg,peak_a:d.peak_a,rms_a:d.rms_a,pout_w:d.pout_w,p0_w:d.p0_w,p90_w:d.p90_w})):DATA.sweep;
  const keys=Object.keys(items[0]);
  download(({csv:'MFT-spacing',trace:'MFT-'+d.gap+'mm-current',dabCsv:'DAB-sweep'})[id]+'.csv',
    [keys,...items.map(r=>keys.map(k=>r[k]))].map(row=>row.join(',')).join('\r\n'),'text/csv');
}
function search(){
  modal('查找命令','<input id="query" placeholder="输入菜单名称或功能，如「绕组」"><div id="commands"></div>');
  const input=$('#query');
  const update=()=>{
    const matches=Object.keys(actions).filter(id=>!['undo','redo','search'].includes(id)&&actions[id][0].toLowerCase().includes(input.value.trim().toLowerCase()));
    show('#commands',matches.map(id=>actionButton(id,true)).join('')||'<p>没有匹配的命令。</p>');
  };
  input.oninput=update;input.focus();update();
  input.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();$('#commands button')?.click()}};
}
function act(id,anchor){
  if(busy)return;
  const [cmd,arg]=id.split(':'),d=current();
  if(dialog.open)dialog.close();
  if(menus[id]){
    if(!anchor||!anchor.getClientRects().length||anchor.closest('#fly,dialog'))anchor=$('.search');
    return popup(id,anchor);
  }
  if(cmd==='tab'){tab=arg;collapsed=false;ribbon();return}
  if(id==='fieldCsv')return exportFlux(current());
  if(id==='inputJson')return exportInput();
  if(id==='loadCurrent'){draft=null;return paramEditor()}
  if(id==='run'&&live){if(small.matches)left=right=false;return runLive()}
  if(id==='design'&&view!=='design'){draft=null;if(small.matches){left=right=false}}
  if(id==='gap'&&live){tab='磁件设计';return act('design')}
  if(cmd==='pick'){change(Number(arg));return}
  if(cmd==='base'||cmd==='suggest'){
    view=selected='compare';bottom=true;dock='wave';
    return cmd==='base'?change(index,Number(arg)):change(Number(arg),index);
  }
  if(id==='swap')return change(baseIndex,index);
  if(id==='less'||id==='more')return change(index+(id==='more'?1:-1));
  if(id==='pairCsv')return saveComparison();
  if(id==='svg')return download('MFT-'+d.gap+'mm.svg',windingDrawing(d),'image/svg+xml');
  if(id==='dimensions'||id==='cells'){
    if(id==='dimensions')dimensions=!dimensions;else meshLines=!meshLines;
    return crossSection();
  }
  if(cmd==='fold'){
    if(arg)folded.has(arg)?folded.delete(arg):folded.add(arg);
    else folded=new Set(folded.size?[]:['model']);
    return tree();
  }
  if(cmd==='hide'){hidden[arg]=!hidden[arg];view='model';selected=arg;return render()}
  if(id.startsWith('font')){fs=Number(id.slice(4));layout();drawGraph();return}
  if(['csv','trace','dabCsv'].includes(id))return csv(id);
  if(['new','open','save'].includes(id)){
    if(id==='save'&&view==='design'){
      try{makeStudy(draft)}catch(e){return toast(e.message)}
    }
    if(id==='save')download('MFT-100kW.wlproj',JSON.stringify(projectPayload()),'application/json');
    if(id==='open')$('#file').click();
    if(id==='new')modal('新建工程','<p>从 100 kW 中频变压器示例开始，重置间距与视图。需要保留当前设置时，请先保存工程。</p>'+button('start','使用示例新建','file-plus-2','primary'));
    return;
  }
  if(id==='undo'&&undo.length){redo.push([index,baseIndex]);return change(...undo.pop(),false)}
  if(id==='redo'&&redo.length){undo.push([index,baseIndex]);return change(...redo.pop(),false)}
  if(id==='collapse'){collapsed=!collapsed;ribbon();return}
  if(id==='search')return search();
  if(id==='close')return;
  if(id==='conditions')return modal('DAB 工况设置',operating()+cell('当前方案',gapSelect())+'<p>本版固定电压、频率和目标功率。独立工况可在 DAB 扫描中查看。</p>'+button('sweep','查看 324 个工况','table-2','primary'));
  if(id==='assistant'){
    const valid=designs.filter(a=>a.status==='PASS'), best=valid.reduce((a,b)=>a.peak_a<b.peak_a?a:b);
    return modal('设计助手 · 本地规则',`<p>当前间距 ${d.gap} mm，${status[d.status]}。在 ${designs.length} 个候选中，${valid.length} 个满足功率与峰值约束。</p>
      <p>若优先降低峰值，建议查看 ${labelOf(best)} 方案，峰值 ${fmt(best.peak_a)} A，有效值 ${fmt(best.rms_a)} A。尚未评估损耗、温升和绝缘。</p>${button('pick:'+best.design_id,'切换至 '+labelOf(best),'check','primary')} ${button('suggest:'+best.design_id,'对比建议方案','split')} ${button('scan','比较全部','chart-column')}`);
  }
  if(id==='keys')return modal('键盘快捷键',Object.entries(shortcuts).map(([k,v])=>cell(actions[k][0],v)).join('')+'<p>Windows 和 Linux 使用 Ctrl 代替 ⌘。某些快捷键可能由浏览器占用。</p>');
  if(id==='help'&&live)return modal('操作指南','<p>打开「参数建模」修改窗口、匝数和厚度。按 F5 或点击「运行求解」，在本机计算二维漏磁场和 DAB 稳态电流。右侧显示上一次已求解的结果。</p><p>导出的 JSON 可交给 wl-cli 复算。自定义方案保存在本次会话中，保存工程后可重新打开并求解。重新载入或离开建模页后，未求解的改动不会自动应用。</p><p>理想高磁导边界，单窗口等效延伸。未计算磁芯饱和、铁损、温升和绝缘。</p>'+button('keys','快捷键','keyboard'));
  if(id==='help')return modal('操作指南','<p>拖动变压器调整视角，滚轮缩放，工程树中的眼睛控制部件显示。拖动面板分隔条可调整布局。</p><p>在「绕组截面」拖动副边，或用右侧选择间距。「方案对比」固定 A 为基准，B 跟随当前间距，交换后可把 A 设为当前方案。通过「分析」比较七组结果或导出数据。底部命令窗口支持 help。</p><p>三维视图仅用于结构示意。场图来自二维窗口计算，回放使用预先求解的数据。</p>'+button('keys','快捷键','keyboard')+button('about','关于','info'));
  if(id==='about'&&live)return modal('WattLattice Studio','<p>Rust · WebAssembly 本地求解版</p><p>原边 1 A 安匝平衡下的窗口漏感与 DAB 单移相稳态计算。文献对照和 DAB 工况表为独立的预计算算例。</p>');
  if(id==='about')return modal('WattLattice Studio','<p>中频变压器与双有源桥联合分析 · 离线交互原型</p><p>使用 Rust 预计算结果。结构示意不按比例，未接入实时求解或在线 AI。工程文件仅保存示例参数与视图偏好。</p>');
  if(['left','right','bottom','reset','start'].includes(id)){
    if(id==='left'){left=!left;if(left&&small.matches)right=false}
    if(id==='right'){right=!right;if(right&&small.matches)left=false}
    if(id==='bottom')bottom=!bottom;
    if(id==='start'||id==='reset'){
      left=right=!small.matches;bottom=true;collapsed=false;fs=14;tab='主页';folded.clear();
      for(const key of ['--left','--right','--bottom'])root.style.removeProperty(key);
      if(id==='start'){designs.splice(sampleCount);draft=null;index=2;baseIndex=3;dimensions=true;meshLines=false;undo=[];redo=[];hidden={};exploded=false;grid=true;view='model';selected='transformer';dock='wave';angle=.49;elevation=.33;zoom=1}
      return render();
    }
    return layout();
  }
  if(documents.includes(id)||id==='mesh'||id==='results'){
    view=({mesh:'field',results:'scan'})[id]||id;
    selected=view==='model'||view==='design'?'transformer':view==='section'?'secondary':view;
    if(view==='compare'){dock='wave';bottom=true}
  }
  if(['core','primary','secondary','base','transformer','gap'].includes(id)){
    selected=id==='gap'?'secondary':id;
    view=['primary','secondary','gap','base'].includes(id)?'section':'model';
    right=!small.matches||id==='gap';
    if(small.matches)left=false;
  }
  if(['grid','fit','plus','minus','explode'].includes(id)){
    const switched=view!=='model';
    view='model';
    if(id==='fit'){angle=.49;elevation=.33;zoom=1}
    if(id==='grid')grid=!grid;
    if(id==='explode')exploded=!exploded;
    if(id==='plus'||id==='minus')zoom=clamp(zoom*(id==='plus'?1.15:1/1.15),.4,2.8);
    if(switched){selected='transformer';return render()}
    return documentPane();
  }
  if(['wave','console','logs','run'].includes(id)){
    dock=id==='run'?'wave':id;bottom=true;
    if(id==='run'){
      const msg=`回放 ${d.gap} mm · 漏感 ${fmt(d.leakage_uh,3)} µH · ${status[d.status]}`;
      logs.push(msg);toast(msg);
    }
  }
  if(small.matches&&anchor?.closest('#project'))left=false;
  render();
  if(id==='gap'){$('#inspector details').open=true;$('#inspector [data-gap]').focus()}
  if(id==='console')$('.cmd input').focus();
}
$('#file').onchange=async e=>{
  try{
    const file=e.target.files[0];if(!file)return;
    if(file.size>65536)throw Error();
    await openProject(JSON.parse(await file.text()));
  }catch{toast('无法打开，请选择由本原型保存的 .wlproj 文件')}
  finally{e.target.value=''}
};
document.addEventListener('click',e=>{
  const fly=$('#fly'),node=e.target.closest('[data-act]');
  const same=!fly.hidden&&fly.dataset.menu===node?.dataset.act;
  fly.hidden=true;
  if(node&&!same)act(node.dataset.act,node);
});
document.addEventListener('input',e=>{
  if(e.target.matches('input[type=range]')){
    const i=+e.target.value;
    $('#inspector select').value=i;
    e.target.setAttribute('aria-valuetext',designs[i].gap+' mm');
  }
});
document.addEventListener('change',e=>{
  if(e.target.matches('[data-base]'))return change(index,+e.target.value);
  if(!e.target.matches('[data-gap],input[type=range]'))return;
  const wasRange=e.target.type==='range';
  change(+e.target.value);
  if(wasRange)$('#inspector input').focus({preventScroll:true});
});
document.addEventListener('keydown',e=>{
  const fly=$('#fly');
  if(e.key==='Escape'){fly.hidden=true;return}
  if(!fly.hidden&&['ArrowUp','ArrowDown'].includes(e.key)){
    e.preventDefault();
    const items=[...fly.querySelectorAll('button:enabled')],i=items.indexOf(document.activeElement);
    items[(i+(e.key==='ArrowUp'?-1:1)+items.length)%items.length].focus();return;
  }
  if(dialog.open||e.defaultPrevented||e.target.matches('input,select')&&e.key!=='F5')return;
  const key=e.key.toLowerCase(),id=e.metaKey||e.ctrlKey?({n:'new',s:'save',o:'open',z:e.shiftKey?'redo':'undo',k:'search'})[key]:({f5:'run',f1:'help'})[key];
  if(id){e.preventDefault();fly.hidden=true;act(id)}
});
for(const bar of document.querySelectorAll('[data-resize]')){
  bar.onpointerdown=e=>{bar.setPointerCapture(e.pointerId);e.preventDefault()};
  bar.onpointermove=e=>{
    if(!bar.hasPointerCapture(e.pointerId))return;
    const id=bar.dataset.resize,rect=$('main').getBoundingClientRect();
    const val=id==='bottom'?clamp(rect.bottom-e.clientY,125,rect.height*.53):
      clamp(id==='left'?e.clientX:innerWidth-e.clientX,200,Math.min(430,innerWidth*.30));
    root.style.setProperty('--'+id,val+'px');
  };
}
small.onchange=()=>{left=right=!small.matches;layout()};
new ResizeObserver(drawGraph).observe($('#plot'));
// Named starting views for reviewing the supplied sample without a web server.
if(live&&location.hash==='#design'){tab='磁件设计';view='design'}else if(location.hash==='#section'){
  tab='磁件设计';view='section';selected='secondary';
}else if(location.hash==='#compare'){
  tab='分析';view=selected='compare';baseIndex=2;index=3;
}
render();

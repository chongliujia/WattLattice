// The window uses solver coordinates. Height runs to the right, width down,
// matching field.csv and the magnetic field document.
const geometry = DATA.window;
let dimensions = true, meshLines = false;
const limit = geometry.dab.peak_limit_a;
const baseline = () => designs[baseIndex];
const margin = d => d.peak_a == null ? null : limit - d.peak_a;
const gapText = d => (Number.isInteger(d.gap)?fmt(d.gap,1):String(d.gap))+' mm';
const delta = (a,b) => a == null || b == null ? null : b - a;

function windingDrawing(d) {
  const geometry=geometryOf(d);
  const [p,s] = geometry.layers;
  const unit = Math.min(700/geometry.height_mm,245/geometry.width_mm), width = geometry.height_mm * unit, height = geometry.width_mm * unit;
  const start = p.gap_before_mm * unit, end = start + p.thickness_mm * unit;
  const top = end + d.gap * unit;
  const x0 = unit*p.bottom_mm, x1 = x0 + unit*p.height_mm;
  const color = '#4b677c', accent = '#007865';
  const label = (x,y,name,anchor='middle',fill=color) =>
    `<text x="${x}" y="${y}" text-anchor="${anchor}" fill="${fill}">${name}</text>`;
  const line = (path,stroke=color) => `<path d="${path}" fill="none" stroke="${stroke}"/>`;
  function horizontal(a,b,y,ref,value) {
    const ext = y < ref ? -6 : 6;
    return line(`M${a} ${ref}V${y+ext} M${b} ${ref}V${y+ext} M${a} ${y}H${b}`) +
      `<path d="M${a} ${y}l9 -3v6zM${b} ${y}l-9 -3v6z" fill="${color}"/>` +
      label((a+b)/2,y-8,value);
  }
  function pack(layer,y,id,kind) {
    const x = unit * layer.bottom_mm, w = unit * layer.height_mm, h = unit * layer.thickness_mm;
    const n = Math.abs(layer.turns), active = selected === id;
    const visible=w/n>4&&h>4?n:1,pad=Math.min(1,h*.1,w*.1);
    const turns = Array.from({length:visible},(_,i)=>
      `<rect x="${x+i*w/visible+pad}" y="${y+pad}" width="${w/visible-2*pad}" height="${h-2*pad}" rx="3.5" fill="url(#${id}Cu)" stroke="${id==='primary'?'#a34b1d':'#b16a18'}"/>`).join('');
    const badge=h>27&&w>135?`<rect x="${width/2-56}" y="${y+h/2-13}" width="112" height="26" rx="4" fill="${active?accent:'#263b49'}"/>
      ${label(width/2,y+h/2+5,kind+'  ·  '+n+' 匝','middle','#fff')}`:'';
    return `<g data-coil="${id}">
      ${turns}
      <rect x="${x-1}" y="${y-1}" width="${w+2}" height="${h+2}" rx="4" fill="transparent" stroke="${active?accent:'#74481f'}" stroke-width="${active?2.8:1}"/>
      ${badge}
    </g>`;
  }
  const pitch = unit*geometry.mesh_mm;
  let mesh='';
  if(meshLines&&d.x_mm&&d.y_mm){
    const rows=d.x_mm.map(v=>v*unit),cols=d.y_mm.map(v=>v*unit);
    const paths=rows.map(y=>`M0 ${y}H${width}`).concat(cols.map(x=>`M${x} 0V${height}`));
    for(let row=1;row<rows.length;row++){
      for(let col=1;col<cols.length;col++){
        paths.push(`M${fmt(cols[col-1])} ${fmt(rows[row-1])}L${fmt(cols[col])} ${fmt(rows[row])}`);
      }
    }
    mesh=`<path d="${paths.join('')}" fill="none" stroke="#102f43" stroke-width=".45" opacity=".55" pointer-events="none"/>`;
  }else if(meshLines&&!d.config){
    mesh=`<rect width="${width}" height="${height}" fill="url(#cells)" opacity=".53" pointer-events="none"/>`;
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${-(900-width)/2+17} -79 900 ${height+162}" font-size="16" font-family="Arial, sans-serif" aria-label="绕组窗口截面，间距 ${gapText(d)}">
    <defs>
      <linearGradient id="primaryCu" x2="0" y2="1"><stop stop-color="#db773a"/><stop offset=".22" stop-color="#ffbc7e"/><stop offset=".82" stop-color="#d97636"/><stop offset="1" stop-color="#ba5825"/></linearGradient>
      <linearGradient id="secondaryCu" x2="0" y2="1"><stop stop-color="#e5942c"/><stop offset=".22" stop-color="#ffda91"/><stop offset=".82" stop-color="#f1a849"/><stop offset="1" stop-color="#d58a27"/></linearGradient>
      <pattern id="hatch" width="6" height="6" patternUnits="userSpaceOnUse"><path d="M0 6L6 0" stroke="#99adba" stroke-width="1.2"/></pattern>
      <pattern id="cells" width="${pitch}" height="${pitch}" patternUnits="userSpaceOnUse"><path d="M0 0H${pitch}V${pitch}L0 0V${pitch}" fill="none" stroke="#102f43" stroke-width=".5"/></pattern>
    </defs>
    <rect x="-11" y="-11" width="${width+22}" height="${height+22}" fill="url(#hatch)" stroke="#7d909f"/>
    <rect width="${width}" height="${height}" fill="white" stroke="#445c70" stroke-width="2"/>
    <rect x="${x0}" y="${end}" width="${x1-x0}" height="${top-end}" fill="#acf0df"/>
    ${pack(p,start,'primary','原边')+pack(s,top,'secondary','副边')}
    ${mesh}
    ${(dimensions||view==='design')?horizontal(0,width,-42,-14,geometry.height_mm+' mm')+
      horizontal(x0,x1,height+53,top+unit*s.thickness_mm+5,p.height_mm+' mm')+
      line(`M-14 0H-49M-14 ${height}H-49M-43 0V${height}`)+
      `<path d="M-43 0l3 9h-6zM-43 ${height}l3 -9h-6z" fill="${color}"/>
      <g transform="translate(-52 ${height/2}) rotate(-90)">${label(0,0,geometry.width_mm+' mm')}</g>`+
      line(`M${x1+1} ${end}H${width+35}M${x1+1} ${top}H${width+35}M${width+27} ${end-25}V${end}M${width+27} ${top}v25M${width+27} ${(end+top)/2}H${width+42}`,accent)+
      `<path d="M${width+27} ${end}l-3 -9h6zM${width+27} ${top}l-3 9h6z" fill="${accent}"/>`+
      label(width+47,(end+top)/2+5, gapText(d),'start',accent):''}
  </svg>`;
}

function crossSection() {
  const d=current();
  show('#view',`<div class="cross">
    <div class="line sectionHead"><h2>绕组截面</h2><div class="tools">
      ${button('dimensions','尺寸','ruler',dimensions?'chosen':'')}
      ${button('cells','网格','grid-3x3',meshLines?'chosen':'')}
      ${tool('svg','download','导出截面 SVG')}
    </div></div>
    <div class="draft">${windingDrawing(d)}</div>
    <div class="line sectionFoot">
      <span>${d.config?button('design','修改尺寸与间距','pencil'):icon('move')+' 拖动副边调整间距'}</span>
      <div class="tools">${button('less','','minus','','减小间距',16,index===0?'disabled':'')}
      ${gapSelect()}${button('more','','plus','','增大间距',16,index>=designs.length-1?'disabled':'')}</div>
      ${button('compare','方案对比','split','primary')}
    </div>
  </div>`);
  const area=$('.draft');
  let drag;
  area.onpointerdown=e=>{
    const coil=e.target.closest('[data-coil]');
    if (!coil || e.button!==0) return;
    if(d.config){act('design');return}
    const scale=area.querySelector('svg').getScreenCTM().d*7;
    drag={id:coil.dataset.coil, y:e.clientY, scale, preview:index};
    area.setPointerCapture(e.pointerId);
  };
  area.onpointermove=e=>{
    if (!drag || drag.id!=='secondary') return;
    const gap=d.gap+(e.clientY-drag.y)/drag.scale;
    const next=designs.slice(0,sampleCount).reduce((a,b)=>Math.abs(b.gap-gap)<Math.abs(a.gap-gap)?b:a);
    const i=designs.indexOf(next);
    if (i===drag.preview) return;
    drag.preview=i;
    area.innerHTML=windingDrawing(next);
    $('.sectionFoot select').value=i;
    $('.sectionFoot span').textContent='松开应用 '+gapText(next);
  };
  area.onpointerup=()=>{
    if(!drag)return;
    selected=drag.id;
    const i=drag.preview;
    drag=null;
    if(i!==index)change(i);
    else {tree();inspector();crossSection()}
  };
  area.onlostpointercapture=()=>{if(drag)crossSection()};
}

const comparisons=[
  ['漏感','leakage_uh','µH',3],
  ['移相角','phase_deg','°',2],
  ['原边峰值','peak_a','A',2],
  ['原边有效值','rms_a','A',2],
  ['峰值裕量','margin_a','A',2]
];
function comparisonRows(a,b) {
  return comparisons.map(([title,key,unit,digits])=>{
    const read=d=>key==='margin_a'?margin(d):d[key];
    return {title,key,unit,digits,a:read(a),b:read(b),diff:delta(read(a),read(b))};
  });
}
function comparison() {
  const a=baseline(), b=current(),maxB=fieldScale(a,b);
  function card(d,ref) {
    const pass=d.status==='PASS';
    return `<div class="case ${ref?'refCase':'liveCase'}">
      <div class="line"><b><em>${ref?'A':'B'}</em>${ref?'基准':'当前'}</b>${gapSelect(ref)}</div>
      <canvas width="1200" height="264" aria-label="${ref?'基准':'当前'}窗口漏磁场"></canvas>
      <div class="verdict ${pass?'pass':'fail'}">${icon(pass?'circle-check':'triangle-alert',15)}<span>${status[d.status]}</span><span class="brief">${pass?'达标':d.status==='PEAK_LIMIT'?'超限':'不可达'}</span></div>
    </div>`;
  }
  const rows=comparisonRows(a,b).map(({title,key,unit,digits,a,b,diff})=>{
    const val=n=>key==='margin_a'&&n<0?`<span class="fail">${fmt(n,digits)}</span>`:fmt(n,digits);
    return [title+' <small>'+unit+'</small>',val(a),val(b),(diff>0?'+':'')+fmt(diff,digits)];
  });
  const missing=[a,b].find(d=>d.peak_a==null);
  const note=missing?gapText(missing)+' 在 90° 时仅达到 '+fmt(missing.p90_w/1000)+' kW，缺少目标工作点的数据。':
    a===b?'当前方案与基准相同。切换任一间距即可比较。':
    '场图共用色标 0–'+maxB+' µT，原边激励 1 A。峰值裕量 = '+limit+' A − 原边峰值。';
  show('#view',`<div class="scroller compare">
    <div class="line"><h2>方案对比</h2><div class="tools">
      ${button('swap','交换 A/B','refresh-cw')}
      ${button('pairCsv','导出 CSV','download')}
    </div></div>
    <div class="cases">${card(a,true)+card(b,false)}</div>
    ${table(['指标','A · 基准','B · 当前','差值 B − A'],rows)}
    <small class="compareNote">${icon('info',14)}${note}</small>
  </div>`);
  paintField($('.refCase canvas'),a,maxB);
  paintField($('.liveCase canvas'),b,maxB);
}
function saveComparison() {
  const a=baseline(), b=current();
  const rows=[['metric','A_reference','B_current','B_minus_A'],
    ['gap_mm',a.gap,b.gap,b.gap-a.gap],['status',a.status,b.status,null],
    ...fields.filter(([key])=>key!=='gap').map(([key])=>{
      const x=caseParams(a)[key],y=caseParams(b)[key];
      return [key==='np'||key==='ns'?key:key+'_mm',x,y,y-x];
    }),
    ...comparisonRows(a,b).map(row=>[row.key,row.a,row.b,row.diff])];
  download('MFT-'+a.gap+'mm-vs-'+b.gap+'mm.csv',rows.map(r=>r.join(',')).join('\r\n'),'text/csv');
}

// The two traces use different switch times. Interpolate at the same time
// within each trace instead of treating the sample indices as a shared axis.
function atTime(trace,t) {
  if (!trace.length) return null;
  if (t<=trace[0][0]) return trace[0][1];
  if (t>=trace.at(-1)[0]) return trace.at(-1)[1];
  let lo=0,hi=trace.length-1;
  while(hi-lo>1) {
    const mid=(lo+hi)>>1;
    if(trace[mid][0]<t)lo=mid;else hi=mid;
  }
  const [x0,y0]=trace[lo],[x1,y1]=trace[hi];
  return y0+(t-x0)*(y1-y0)/(x1-x0);
}

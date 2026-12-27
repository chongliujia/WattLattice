// Parametric orthographic assembly for visual inspection, separate from the 2D solver.
function modelView(angle, elevation, gap, hidden, exploded, zoom,layers){
  const s=Math.sin(angle), c=Math.cos(angle), tilt=Math.sin(elevation), lift=Math.cos(elevation);
  const pt=([x,y,z])=>[c*x-s*y,tilt*(s*x+c*y)-lift*z].map(v=>+v.toFixed(2)).join(',');
  const pieces=[];
  const grad=(id,colors,vertical=false)=>`<linearGradient id="${id}" x2="${vertical?0:1}" y2="${vertical?1:0}">${colors.map((v,i)=>`<stop offset="${i/(colors.length-1)}" stop-color="#${v}"/>`).join('')}</linearGradient>`;
  const defs=grad('steel',['303942','45515a','353f49','29333e','424f59'])+
    grad('wall',['1a232c','2b343d','161f28'],true)+grad('cap',['84919d','677581','505d69'])+
    grad('ins',['f6ddae','fff3cd','ccb389'])+grad('insWall',['9e7747','fff2ce','e5c690','b9965e'])+
    grad('cu',['642b13','c15a25','f79a50','d56023','ac4618','c8591d','e87f31','ffb263','b9501a','7b310e'])+
    grad('amber',['76380c','dc882d','ffce77','e78424','c96516','de7621','ef9b48','ffd684','cc6c16','80370b']);
  const fill=t=>t.startsWith('#')?t:'url(#'+t+')';
  function poly(vertices,color,stroke='#0a132455',w=.7){
    return `<polygon points="${vertices.map(pt).join(' ')}" fill="${fill(color)}" stroke="${stroke}" stroke-width="${w}" stroke-linejoin="round"/>`;
  }
  function segment(a,b,stroke,w){
    return `<path d="M${pt(a)} L${pt(b)}" fill="none" stroke="${stroke}" stroke-width="${w}"/>`;
  }
  function block(x,y,z,dx,dy,dz,top='cap',front='steel',side='wall'){
    const x0=x-dx/2,x1=x+dx/2,y0=y-dy/2,y1=y+dy/2,z0=z-dz/2,z1=z+dz/2;
    const face=(xx,yy)=>[[xx,yy,z0],[xx,yy,z1]];
    const a=face(x0,y1),b=face(x1,y1),d=face(x1,y0),e=face(x0,y0);
    return poly([a[0],a[1],b[1],b[0]],front)+poly([b[0],b[1],d[1],d[0]],side)+
      poly([a[1],b[1],d[1],e[1]],top)+segment(a[1],b[1],'#dce6f6aa',1.2)+segment(b[1],d[1],'#b8c8d699',1);
  }
  function yoke(z){
    let g=block(0,0,z,352,114,37);
    for(let y=-38;y<57;y+=19){
      g+=segment([-176,y,z+18.5],[176,y,z+18.5],'#253443',1.35)
        +segment([-176,y+1.4,z+18.5],[176,y+1.4,z+18.5],'#b7c7d2aa',.95)
        +segment([176,y,z-18.5],[176,y,z+18.5],'#111922',1.4)
        +segment([176,y+1.1,z-18.5],[176,y+1.1,z+18.5],'#9ca9b555',.7);
    }
    for(const x of [-134,134])g+=segment([x,57,z-18],[x,57,z+18],'#1f2833',1)+segment([x,-57,z+18.5],[x,57,z+18.5],'#202b3688',1);
    return g;
  }
  function post(x){
    let g=block(x,0,0,42,114,160);
    for(let y=-38;y<57;y+=19)g+=segment([x+21,y,-80],[x+21,y,80],'#0f1924',1.25)+segment([x+21,y+1,-80],[x+21,y+1,80],'#9baab844',.8);
    return g+segment([x-21,57,0],[x+21,57,0],'#162431',1.4)+segment([x+21,57,0],[x+21,-57,0],'#0e1724',1.4);
  }
  // Rounded winding packages with projected turns and thin interlayer insulation.
  function winding(z,h,rx,ry,count,color){
    const r=30,path=(v)=>`M${pt([-rx,-ry+r,v])} Q${pt([-rx,-ry,v])} ${pt([-rx+r,-ry,v])} L${pt([rx-r,-ry,v])} Q${pt([rx,-ry,v])} ${pt([rx,-ry+r,v])} L${pt([rx,ry-r,v])} Q${pt([rx,ry,v])} ${pt([rx-r,ry,v])} L${pt([-rx+r,ry,v])} Q${pt([-rx,ry,v])} ${pt([-rx,ry-r,v])}Z`;
    let g='';
    for(let j=0;j<count;j++){
      const mid=z-h/2+h/count*(j+.5),weight=h*lift/count;
      for(const [dz,sw,col] of [[0,weight+1,'#652505'],[.12,Math.max(.2,weight-.35),fill(color)],[h/count*.29,.85,'#ffe1a67a']])
        g+=`<path d="${path(mid+dz)}" fill="${fill(color)}" stroke="${col}" stroke-width="${sw}" stroke-linejoin="round"/>`;
    }
    return g;
  }
  const spacer=exploded?45:0;
  const [p,s2]=layers, share=128*p.thickness_mm/(p.thickness_mm+s2.thickness_mm);
  const hp=Math.min(112,Math.max(16,share)), hs=128-hp;
  gap=Math.min(gap,5);
  const ins=z=>block(0,0,z,217,168,6,'ins','insWall','#bda473');
  if(!hidden.core)pieces.push(yoke(-98-spacer),post(-155));
  if(!hidden.base)pieces.push(ins(-73-spacer*.4));
  if(!hidden.primary)pieces.push(winding(-68+hp/2-gap*.5-spacer*.45,hp,101,82,Math.min(60,p.turns),'cu'));
  if(!hidden.base)pieces.push(ins(hp-64));
  if(!hidden.secondary)pieces.push(winding(68-hs/2+gap*.5+spacer*.45,hs,101,82,Math.min(60,-s2.turns),'amber'));
  if(!hidden.base)pieces.push(ins(73+spacer*.4));
  if(!hidden.core)pieces.push(post(155),yoke(98+spacer));
  const scale=zoom*(exploded?.8:1);
  return `<svg viewBox="-262 -205 524 410" aria-label="中频变压器结构示意" xmlns="http://www.w3.org/2000/svg"><defs>${defs}</defs><g transform="scale(${scale})">${pieces.join('')}</g></svg>`;
}

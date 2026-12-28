// Per-run figures from the raw data: node analyse.mjs <dir> [json out]
import fs from 'node:fs'
const dir=process.argv[2], all=[]
for(const f of fs.readdirSync(dir).filter(f=>f.endsWith('.json')).sort()){
  const j=JSON.parse(fs.readFileSync(`${dir}/${f}`)), gpu=fs.readFileSync(`${dir}/${f.replace('.json','.gpu.csv')}`,'utf8').trim().split(/\r?\n/).map(l=>l.split(';')).map(([t,p,e,v])=>[+t,+p,e,+v])
  const at=(rows,t)=>{let b=rows[0];for(const r of rows)if(Math.abs(r[0]-t)<Math.abs(b[0]-t))b=r;return b}
  Object.entries(j.scenes).forEach(([s,x],i)=>{
    const [a,b]=j.windows[i], t=x.frame_ms.slice().sort((p,q)=>p-q), n=t.length, sum=t.reduce((p,q)=>p+q,0)
    const low=q=>{const k=Math.max(1,Math.ceil(n*q)),w=t.slice(n-k);return 1000*k/w.reduce((p,q)=>p+q,0)}
    const c0=at(j.cpu,a),c1=at(j.cpu,b),w=c1[0]-c0[0], busy=(c1[3]-c0[3])-(c1[2]-c0[2]), own=c1[1]-c0[1]
    const g=(mine)=>{const eng={};for(const [T,p,e,v] of gpu){if(T<a-.5||T>b+.5||(p===j.pid)!==mine)continue;const k=p+e;(eng[k]??=[]).push([T,v])}
      let tot=0;for(const r of Object.values(eng)){const d=(r.at(-1)[1]-r[0][1])/1e7,dt=r.at(-1)[0]-r[0][0];if(dt>5)tot+=d/dt}return 100*tot}
    const rss=j.rss.filter(r=>r[0]>=a&&r[0]<=b).map(r=>r[1]/2**20)
    all.push({setup:j.setup,round:j.round,scene:s,wall:+(b-a).toFixed(1),sum:+(sum/1000).toFixed(1),fps:1000*n/sum,low1:low(.01),low01:low(.001),p50:t[Math.ceil(n*.5)-1],p99:t[Math.ceil(n*.99)-1],max:t[n-1],load:x.load_s,cpu:100*own/w/4,other:100*(busy-own)/w/4,gpu:g(true),gpuOther:g(false),rss:Math.max(...rss),title:j.startup.title_s,world:j.startup.world_s,peak:j.memory.rss_peak_mb,backend:j.renderer?.backend})
  })}
if(process.argv[3])fs.writeFileSync(process.argv[3],JSON.stringify(all))
for(const r of all)console.log(Object.values(r).map(v=>typeof v==='number'?+v.toFixed(1):v).join('\t'))

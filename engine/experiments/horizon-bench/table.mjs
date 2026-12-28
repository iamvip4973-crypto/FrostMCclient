import fs from 'node:fs'
const T=[12.706,4.303,3.182,2.776,2.571,2.447], r=JSON.parse(fs.readFileSync(process.argv[2]||'runs.json'))
const S=v=>{const n=v.length,m=v.reduce((a,b)=>a+b,0)/n,sd=Math.sqrt(v.reduce((a,b)=>a+(b-m)**2,0)/(n-1));return[m,n>1?T[n-2]*sd/Math.sqrt(n):NaN]}
const names=['vanilla','sodium','stack','horizon','frost-old','frost','frost-own','frost-mods'].filter(n=>r.some(x=>x.setup===n)), keys=['fps','low1','low01','p50','p99','max','load','cpu','gpu','rss','other']
const f=([m,c],d=1)=>`${m.toFixed(d)} ± ${c.toFixed(d)}`
for(const sc of ['village','forest','ocean','mountain']){console.log('\n'+sc+'\tn\t'+keys.join('\t'));for(const n of names){const q=r.filter(x=>x.setup===n&&x.scene===sc);console.log(n+'\t'+q.length+'\t'+keys.map(k=>f(S(q.map(x=>x[k])))).join('\t'))}}
console.log('\nmean over scenes per round\t'+keys.join('\t'))
const per=(n,k)=>[...new Set(r.filter(x=>x.setup===n).map(x=>x.round))].map(rd=>{const q=r.filter(x=>x.setup===n&&x.round===rd);return q.reduce((a,x)=>a+x[k],0)/q.length})
for(const n of names)console.log(n+'\t'+[...keys,'title','world','peak'].map(k=>k+' '+f(S(per(n,k)))).join('\t'))

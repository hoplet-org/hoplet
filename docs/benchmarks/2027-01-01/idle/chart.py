import json,statistics as st
out="""<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width"><title>Matched idle memory</title><style>body{font:15px system-ui;margin:20px;background:#faf9f5;color:#232725}h2{margin:0}p{font-size:13px;color:#525953}section{display:grid;grid-template-columns:75px 1fr 75px;gap:8px;align-items:center;margin:18px 0}div{display:flex}i{display:inline-block;height:17px}b{text-align:right}span{white-space:nowrap;margin-right:15px}span i{width:11px;height:11px;margin-right:5px}</style><h2>Idle memory with one Nginx app</h2><p>Median process memory in MiB · 31 samples per platform after reboot</p>"""
colors=['#167660','#4d77ab','#a6a5a0','#cf812e']
for n,c in zip(['Platform services','Reverse proxy','Runtime','App'],colors):out+=f'<span><i style="background:{c}"></i>{n}</span>'
for name in ['dokku','hoplet','dokploy','coolify']:
 d=json.load(open(name+'-pss.json'));assert d['hash']==json.load(open('../hoplet.json'))['hash']
 a=[]
 for row in d['rows']:
  k=row['kib']
  if 'other/dokku-event-lis' in k:k['platform/listener']=k.pop('other/dokku-event-lis')
  a.append([sum(v for key,v in k.items() if key.startswith(g+'/'))/1024 for g in ['platform','proxy','runtime','app']])
 out+='<section>'+name.capitalize()+'<div>'+''.join(f'<i style="width:{st.median(vals)/10}%;background:{c}"></i>' for vals,c in zip(zip(*a),colors))+f'</div><b>{st.median(map(sum,a)):.1f}</b></section>'
open('memory.html','w').write(out+'<p>Totals use the median of per-sample sums. OS processes and kernel memory are excluded.</p>')

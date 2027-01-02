import glob,json,statistics as st
for f in glob.glob('*-pss.json'):
 if not open(f).read():continue
 d=json.load(open(f));rows=d['rows']
 for row in rows:
  k=row["kib"]
  if "other/dokku-event-lis" in k:k["platform/dokku-event-listener"]=k.pop("other/dokku-event-lis")
 print(d['name'],d['hash'][:8],len(rows),rows[0]['uptime'],rows[-1]['uptime'])
 for g in ['platform','proxy','platform proxy','runtime','app','platform proxy runtime app','guest']:
  a=[(r['guest'] if g=='guest' else sum(v for k,v in r['kib'].items() if k.split('/')[0] in g.split()))/1024 for r in rows]
  print(g,*[round(fn(a),2) for fn in (min,st.median,max)])
 print({k:round(st.median(r['kib'].get(k,0) for r in rows)/1024,2) for k in rows[0]['kib'] if not k.startswith('other/')})

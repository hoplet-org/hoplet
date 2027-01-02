import json,re,statistics as st,sys
for f in sys.argv[1:]:
 d=json.load(open(f));i=d['idle'];r=d['runs'];s=i['samples'];l=sorted(sum([x['latency'] for x in r],[]))
 print(f,d['hash'][:8],len(r),'mem cpu write',i['memory'],round(i['cpu'],2),round(s[-1][3]-s[0][3],2),'pct',*[round(l[int(len(l)*q)-1],3) for q in [.5,.95,.99]])
 for x in r:
  w=x['wrk'];print(re.search('Requests/sec: +([.0-9]+)',w)[1],round(x['cpu'],1),round(x['mem']),[k for k in w.splitlines() if 'errors' in k or 'Non-' in k or 'requests in' in k])

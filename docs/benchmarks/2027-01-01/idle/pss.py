import time,glob,json,subprocess as sp,collections,hashlib,http.client,sys
platform=sys.argv[1]
def containers():
 return dict(line.split(' ',1) for line in sp.check_output(['docker','ps','--no-trunc','--format','{{.ID}} {{.Names}}'],text=True).splitlines())
def probe():
 c=http.client.HTTPConnection('127.0.0.1',timeout=5)
 c.request('GET','/',headers={'Host':'web.test'})
 r=c.getresponse();b=r.read()
 assert r.status==200 and b'Welcome to nginx!' in b
 return hashlib.sha256(b).hexdigest()
def uptime():return float(open('/proc/uptime').read().split()[0])
def sample():
 d=collections.Counter()
 for p in glob.glob('/proc/[0-9]*/'):
  try:
   n=open(p+'comm').read().strip()
   cg=open(p+'cgroup').read()
   k=next((v for id,v in ids.items() if id in cg),None)
   if k:
    g='app' if k.startswith(('k6v','hoplet-web','bench.web','app-reboot')) else 'proxy' if k in ['coolify-proxy','dokploy-traefik'] else 'platform'
    n=k.split('.')[0]
   elif any('/'+v+'.service' in cg for v in ['hoplet','nginx','caddy']):
    n=next(v for v in ['hoplet','nginx','caddy'] if '/'+v+'.service' in cg)
    g='platform' if n=='hoplet' else 'proxy'
   elif n.startswith(('docker','containerd','runc')):g='runtime'
   else:g='other'
   for line in open(p+'smaps_rollup'):
    if line.startswith('Pss:'):
     d[g+'/'+n]+=int(line.split()[1]);break
  except (OSError,StopIteration):pass
 m={l.split(':')[0]:int(l.split()[1]) for l in open('/proc/meminfo')}
 return dict(uptime=uptime(),guest=m['MemTotal']-m['MemAvailable'],kib=d)
time.sleep(max(0,125-uptime()))
h=probe();ids=containers()
assert uptime()<150
rows=[]
for i in range(31):
 time.sleep(max(0,150+i-uptime()));rows.append(sample())
assert probe()==h and containers()==ids
print(json.dumps(dict(name=platform,containers=list(ids.values()),hash=h,rows=rows),indent=1))

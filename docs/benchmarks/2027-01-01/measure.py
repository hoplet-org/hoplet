import time,statistics as st,subprocess as sp,sys,json,http.client,hashlib
name,host=sys.argv[1:]
def sample():
 m={l.split(':')[0]:int(l.split()[1]) for l in open('/proc/meminfo')}
 c=list(map(int,open('/proc/stat').readline().split()[1:9]))
 return [(m['MemTotal']-m['MemAvailable'])/1024,sum(c)-c[3]-c[4],time.monotonic(),int(open('/sys/block/vda/stat').read().split()[6])/2048]
def interval(seconds):
 s=[sample()]
 for _ in range(seconds):
  time.sleep(1);s.append(sample())
 return dict(memory=st.median(x[0] for x in s),cpu=(s[-1][1]-s[0][1])/(s[-1][2]-s[0][2]),samples=s)
def get(c):
 t=time.perf_counter()
 c.request('GET','/',headers={'Host':host})
 r=c.getresponse();b=r.read()
 assert r.status==200 and b'Welcome to nginx!' in b,(r.status,b[:100])
 return (time.perf_counter()-t)*1000,hashlib.sha256(b).hexdigest()
c=http.client.HTTPConnection('127.0.0.1',timeout=3)
print(name,get(c),flush=True)
out={'name':name,'hash':get(c)[1],'idle':interval(60),'runs':[]}
for i in range(3):
 times=[]
 for j in range(500):
  times.append(get(c)[0]);time.sleep(.01)
 cmd=['wrk','-t2','-c16','-H','Host: '+host,'--latency','http://127.0.0.1/']
 sp.check_output(cmd+['-d2s'])
 a=sample();w=sp.check_output(cmd+['-d15s']).decode();b=sample()
 out['runs'].append(dict(latency=times,wrk=w,cpu=(b[1]-a[1])/(b[2]-a[2]),mem=b[0]))
 print(st.median(times),sorted(times)[474],w,flush=True)
 json.dump(out,open(name+'.json','w'))
 time.sleep(3)

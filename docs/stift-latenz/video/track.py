import subprocess, sys
f,a,b,y0,y1,mode,thr=sys.argv[1],int(sys.argv[2]),int(sys.argv[3]),int(sys.argv[4]),int(sys.argv[5]),sys.argv[6],int(sys.argv[7])
W=3840;H=y1-y0
plane='format=gray' if mode=='dark' else 'extractplanes=r'
vf=f"select='between(n,{a},{b})',crop={W}:{H}:0:{y0},{plane}"
p=subprocess.Popen(['ffmpeg','-v','error','-i',f,'-vf',vf,'-fps_mode','passthrough','-f','rawvideo','-pix_fmt','gray','-'],stdout=subprocess.PIPE)
n=a
while True:
    d=p.stdout.read(W*H)
    if len(d)<W*H: break
    rows=[d[i*W:(i+1)*W] for i in range(0,H,2)]
    if mode=='dark': col=[min(r[x] for r in rows) for x in range(0,W,2)]; hit=[v<thr for v in col]
    else: col=[max(r[x] for r in rows) for x in range(0,W,2)]; hit=[v>thr for v in col]
    runs=[];s=None
    for i,h in enumerate(hit+[False]):
        if h and s is None: s=i
        if not h and s is not None:
            if i-s>=3: runs.append((s*2,i*2))
            s=None
    print(n,' '.join(f"{u}-{v}" for u,v in runs)); n+=1

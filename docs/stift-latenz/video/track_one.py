import subprocess, sys
f,a,b,y0,y1=sys.argv[1],int(sys.argv[2]),int(sys.argv[3]),int(sys.argv[4]),int(sys.argv[5])
W=3840;H=y1-y0
vf=f"select='between(n,{a},{b})',crop={W}:{H}:0:{y0}"
p=subprocess.Popen(['ffmpeg','-v','error','-i',f,'-vf',vf,'-fps_mode','passthrough','-f','rawvideo','-pix_fmt','rgb24','-'],stdout=subprocess.PIPE)
n=a
def runs(h,mn):
    o=[];s=None
    for i,v in enumerate(h+[False]):
        if v and s is None:s=i
        if not v and s is not None:
            if i-s>=mn:o.append((s*2,i*2))
            s=None
    return o
while True:
    d=p.stdout.read(W*H*3)
    if len(d)<W*H*3: break
    ink=[False]*(W//2); pen=[False]*(W//2)
    for y in range(0,H,2):
        off=y*W*3
        for x in range(0,W//2):
            i=off+x*6; r,g,b=d[i],d[i+1],d[i+2]
            if r-b>50 and r>110: ink[x]=True
            elif r-b>-12 and r-b<40 and g-b>-20: pen[x]=True
    print(n,'ink',runs(ink,3)[-3:],'pen',runs(pen,8)[-3:],flush=True); n+=1

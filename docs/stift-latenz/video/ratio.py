import sys, re, ast
rows=[]
if sys.argv[2]=='dark':
    for l in open(sys.argv[1]):
        a=l.split()
        if not a: continue
        r=[tuple(map(int,x.split('-'))) for x in a[1:] if x.count('-')==1]
        pen=[x for x in r if 60<=x[1]-x[0]<=260]
        if not pen: continue
        p=pen[-1][0]; ink=[x for x in r if x[1]<=p-5 and x[1]-x[0]>30]
        if ink: rows.append((int(a[0]),ink[-1][1],p))
else:
    for l in open(sys.argv[1]):
        m=re.match(r'(\d+) ink (\[.*\]) pen (\[.*\])',l)
        if not m: continue
        ink=ast.literal_eval(m[2]); pen=ast.literal_eval(m[3])
        if not ink: continue
        e=ink[-1][1]; c=[x for x in pen if x[0]>e-5 and 100<=x[1]-x[0]<=700]
        if c: rows.append((int(m[1]),e,c[0][0]))
v=[];sp=[]
for a,b in zip(rows,rows[1:]):
    if b[0]==a[0]+1 and b[2]-a[2]>15:
        v.append((b[2]-b[1])/(b[2]-a[2])); sp.append(b[2]-a[2])
v2=sorted(v)
if v2:
    m=v2[len(v2)//2]; print(f'  n={len(v)} Tempo median {sorted(sp)[len(sp)//2]} px/Bild  Rueckstand median {m:.1f} Bilder = {m*1000/60:.0f} ms bei 60 Bildern/s  (p25 {v2[len(v2)//4]*1000/60:.0f} ms, p75 {v2[3*len(v2)//4]*1000/60:.0f} ms)')
    print('  Verlauf ms:',' '.join(str(round(x*1000/60)) for x in v))
else: print('  keine Daten',rows[:5])

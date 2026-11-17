#!/usr/bin/env python3
"""Trains a shared context prediction; no hard horizon shortening as an error substitute.

All contacts and contact ends are taken into account. The test files influence neither
normalization nor weights or model selection. numpy is enough; the model later needs no Python runtime.
"""
import os
os.environ.setdefault('OPENBLAS_NUM_THREADS', '1')
os.environ.setdefault('OMP_NUM_THREADS', '1')
import argparse
import hashlib
import json
from pathlib import Path
import struct
import numpy as np

STEP = 7.5
HZ = np.array([10., 20., 30., 40., 60., 80.])
K = 24

def smoothstep(x, lo, hi):
    t=np.clip((x-lo)/(hi-lo),0,1)
    return t*t*(3-2*t)

def motion_context(points,age,previous_duration,previous_length):
    n=len(points); i=np.arange(n)
    index=np.maximum(i[:,None]-np.arange(K,-1,-1)[None,:],0)
    window=points[index]
    steps=np.diff(window,axis=1)
    lengths=np.linalg.norm(steps,axis=2)
    path=lengths.sum(axis=1)
    chord=np.linalg.norm(window[:,-1]-window[:,0],axis=1)
    straight=chord/np.maximum(path,.001)
    angles=np.arctan2(steps[:,:,1],steps[:,:,0])
    turns=np.remainder(np.diff(angles,axis=1)+np.pi,2*np.pi)-np.pi
    turns=np.where((lengths[:,1:]>.05)&(lengths[:,:-1]>.05),turns,0)
    signs=np.where(np.abs(turns)>.08,np.sign(turns),0)
    previous=np.maximum.accumulate(np.where(signs!=0,np.arange(K-1)[None,:],-1),axis=1)
    filled=np.where(previous>=0,np.take_along_axis(signs,np.maximum(previous,0),axis=1),0)
    flips=(filled[:,1:]*filled[:,:-1]<0).sum(axis=1)
    line=smoothstep(straight,.88,.99)*smoothstep(age,80,220)*smoothstep(path,6,20)
    wave=smoothstep(flips,1,3)*smoothstep(straight,.15,.55)*smoothstep(np.abs(turns).sum(axis=1),1,2.5)*(1-line)
    short=(1-smoothstep(previous_duration,100,500))*(1-smoothstep(previous_length,6,30))
    writing=short*(1-line)*(1-wave*.6)
    line*=1-writing;wave*=1-writing
    free=np.maximum(0,1-writing-line-wave)
    probs=np.column_stack((np.full(n,writing) if np.ndim(writing)==0 else writing,line,wave,free))
    return probs/np.maximum(probs.sum(axis=1,keepdims=True),1e-8)


def load(path):
    strokes, cur, previous = [], [], None
    for line in Path(path).read_text(encoding='utf-8').splitlines():
        a = line.split()
        if len(a) < 6 or a[0] != 'HID' or a[3] != '20':
            continue
        b = bytes.fromhex(a[5])
        x, y, pressure, tick = (int.from_bytes(b[i:i+2], 'little') for i in (2, 4, 6, 20))
        gap = previous is not None and not 74 <= ((tick-previous) & 65535) <= 76
        previous = tick
        if gap or pressure == 0:
            if cur:
                strokes.append(np.array(cur))
            cur = []
        if pressure:
            cur.append((x/97., y/97., pressure/4095.))
    if cur:
        strokes.append(np.array(cur))
    return strokes


def dataset(paths):
    features, targets, bases, scales, headings, ids, positions = [], [], [], [], [], [], []
    offset = 0
    for path in paths:
        context_duration, context_length = 250., 25.
        strokes = load(path)
        for sid, stroke in enumerate(strokes):
            n = len(stroke)
            p = stroke[:, :2]
            i = np.arange(n)
            d = p-p[np.maximum(i-3, 0)]
            direction = np.arctan2(d[:, 1], d[:, 0])
            c, s = np.cos(direction), np.sin(direction)
            # Time actually available at the stroke start, no artificial slow start.
            speed = np.linalg.norm(d, axis=1)/np.maximum(np.minimum(i, 3)*STEP, STEP)
            scale = np.maximum(speed*30., 0.5)
            lag = np.maximum(i[:, None]-np.arange(1, K+1)[None, :], 0)
            delta = p[lag]-p[:, None, :]
            history = np.empty((n, K*2))
            history[:, 0::2] = (delta[:, :, 0]*c[:, None]+delta[:, :, 1]*s[:, None])/scale[:, None]
            history[:, 1::2] = (-delta[:, :, 0]*s[:, None]+delta[:, :, 1]*c[:, None])/scale[:, None]
            length = np.r_[0., np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))]
            chord = np.linalg.norm(p-p[0], axis=1)
            pressure = stroke[:, 2]
            context=motion_context(p,i*STEP,context_duration,context_length)
            f = np.column_stack((history,
                np.log1p(speed*1000.)/7., np.log1p(i*STEP)/7.,
                np.log1p(length)/5., chord/np.maximum(length, 0.1),
                np.full(n, np.log1p(context_duration)/7.),
                np.full(n, np.log1p(context_length)/5.),
                pressure, pressure-pressure[np.maximum(i-3, 0)],context))
            base = np.zeros((n, 12))
            base[:, 0::2] = speed[:, None]*HZ[None, :]/scale[:, None]
            y = np.empty((n, 12))
            for h, time in enumerate(HZ):
                t = np.minimum(i+time/STEP, n-1)
                a = t.astype(int); b = np.minimum(a+1, n-1); fract = t-a
                future = p[a]*(1-fract[:, None])+p[b]*fract[:, None]-p
                y[:, h*2] = (future[:, 0]*c+future[:, 1]*s)/scale
                y[:, h*2+1] = (-future[:, 0]*s+future[:, 1]*c)/scale
            # No prediction attempt before at least four real positions.
            take = i >= 3
            features.append(f[take]); targets.append(y[take]-base[take]); bases.append(base[take])
            scales.append(scale[take]); headings.append(direction[take])
            ids.append(np.column_stack((np.full(take.sum(), offset+sid), i[take], np.full(take.sum(), n))))
            positions.append(p[take])
            if n >= 4:
                context_duration += .35*((n-1)*STEP-context_duration)
                context_length += .35*(length[-1]-context_length)
        offset += len(strokes)
    return dict(x=np.concatenate(features), y=np.concatenate(targets), base=np.concatenate(bases),
                scale=np.concatenate(scales), heading=np.concatenate(headings), ids=np.concatenate(ids),
                pos=np.concatenate(positions))


def rows_dataset(paths):
    """Features and targets exported by the Rust predictor (examples/ink_frames.rs --dump)."""
    all_rows = [np.fromfile(p, dtype='<f4') for p in paths]
    columns = int(json.loads(Path(paths[0]+'.json').read_text())['columns'])
    rows = np.concatenate([r.reshape(-1, columns) for r in all_rows]).astype(np.float64)
    inputs = columns-20
    x = rows[:, :inputs]
    scale, c, s, speed, at, remaining, contact, _ = rows[:, inputs:inputs+8].T
    truth = rows[:, inputs+8:]
    base = np.zeros((len(rows), 12))
    base[:, 0::2] = speed[:, None]*HZ[None, :]/scale[:, None]
    # Contact numbers restart per file: make them unique across file boundaries.
    offset = 0.
    unique = []
    start = 0
    for r in all_rows:
        n = len(r)//columns
        part = contact[start:start+n]
        unique.append(part+offset)
        offset += part.max()+1 if n else 0
        start += n
    contact = np.concatenate(unique)
    changes = np.r_[0, np.flatnonzero(np.diff(contact))+1, len(contact)]
    index = np.zeros(len(contact), dtype=np.int64)
    length = np.zeros(len(contact), dtype=np.int64)
    for a, b in zip(changes[:-1], changes[1:]):
        index[a:b] = np.arange(b-a)+3
        length[a:b] = b-a+3
    return dict(x=x, y=truth/scale[:, None]-base, base=base, scale=scale, heading=np.arctan2(s, c),
                ids=np.column_stack((contact.astype(np.int64), index, length)),
                pos=np.zeros((len(rows), 2)))


def forward(x, params):
    w1,b1,w2,b2,w3,b3 = params
    a = np.tanh(x@w1+b1)
    b = np.tanh(a@w2+b2)
    return b@w3+b3, (x,a,b)

def read_model(path):
    raw = path.read_bytes()
    sizes = (60, 96, 48, 12)
    header = struct.pack('<4s5I', b'INK1', *sizes, 2)
    shapes = [(60,), (60,), (60, 96), (96,), (96, 48), (48,), (48, 12), (12,)]
    count = sum(int(np.prod(shape)) for shape in shapes)
    if raw[:24] != header or len(raw) != 24 + 4 * count:
        raise ValueError(f'Unerwartetes Ink-Modell: {path}')
    weights = np.frombuffer(raw, dtype='<f4', offset=24)
    arrays = []
    offset = 0
    for shape in shapes:
        n = int(np.prod(shape))
        arrays.append(weights[offset:offset+n].reshape(shape).copy())
        offset += n
    mean, std, *params = arrays
    return mean, std, params

def temporal_gradient(ex, ey, scales, positions):
    """Consistency at the same absolute target time over two scans.

    Compares the errors, not the trajectories themselves. Real curves and
    acceleration stay in the target. Fast changes of direction are weighted
    less, because the newly arrived point then carries valuable information.
    """
    world = np.stack((ex, ey), axis=-1) * scales[:, :, None, None]
    mix = (STEP / np.diff(HZ))[None, :, None]
    delta = (1-mix)*world[:, 1, :-1] + mix*world[:, 1, 1:] - world[:, 2, :-1]
    steps = np.diff(positions, axis=1)
    change = np.linalg.norm(steps[:, 1]-steps[:, 0], axis=1)
    speed = np.linalg.norm(steps[:, 1], axis=1)
    trust = 1-smoothstep(change / (.1 + speed), .2, .8)
    correction = np.clip(delta, -1.5, 1.5) * trust[:, None, None]
    result = np.zeros_like(world)
    result[:, 1, :-1] += (1-mix)*correction
    result[:, 1, 1:] += mix*correction
    result[:, 2, :-1] -= correction
    return result * scales[:, :, None, None]


def metrics(data, predicted, horizon=70):
    actual = data['y']+data['base']
    if horizon == 70:
        p = .5*(predicted[:, 8:10]+predicted[:, 10:12])
        y = .5*(actual[:, 8:10]+actual[:, 10:12])
    else:
        j = 2 * list(HZ).index(horizon)
        p, y = predicted[:, j:j+2], actual[:, j:j+2]
    p, y = p*data['scale'][:, None], y*data['scale'][:, None]
    e = p-y; distance = np.linalg.norm(y, axis=1)
    over = np.where(distance>.05, np.maximum(np.sum(e*y, axis=1)/np.maximum(distance, 1e-9),0), np.linalg.norm(p,axis=1))
    def report(a):
        return dict(mean=float(np.mean(a)),p95=float(np.percentile(a,95)),p99=float(np.percentile(a,99)))
    c,s = np.cos(data['heading']),np.sin(data['heading'])
    world = np.column_stack((p[:,0]*c-p[:,1]*s,p[:,0]*s+p[:,1]*c))
    valid = (data['ids'][2:,0] == data['ids'][:-2,0]) & (data['ids'][2:,1] == data['ids'][:-2,1]+2)
    jerk = np.linalg.norm(world[2:]-2*world[1:-1]+world[:-2],axis=1)[valid]
    short = data['ids'][:,2] <= 30
    lag = np.maximum(-np.sum(e*y, axis=1)/np.maximum(distance, 1e-9),0)
    interior = data['ids'][:, 1]+horizon/STEP <= data['ids'][:, 2]-1
    return dict(points=len(p),error_mm=report(np.linalg.norm(e,axis=1)),overshoot_mm=report(over),
                interior_lag_mm=report(lag[interior]),
                tail_second_difference_mm=report(jerk),short_overshoot_mm=report(over[short]))


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--train',nargs='+',default=[])
    ap.add_argument('--corpus',type=Path,help='Manifest des gemeinsamen Trainingsdatenordners')
    ap.add_argument('--valid',nargs='+',default=[])
    ap.add_argument('--test',nargs='*',default=[])
    ap.add_argument('--out',type=Path,required=True)
    ap.add_argument('--epochs',type=int,default=100)
    ap.add_argument('--jerk',type=float,default=.25)
    ap.add_argument('--multi-horizon',action='store_true',
                    help='Gewichtet die kurzen Produktionshorizonte und 60 ms; Modellwahl an mehreren Zeitzielen.')
    ap.add_argument('--time-consistency', type=float, default=0.,
                    help='Konsistenzstrafe bei gleicher absoluter Zielzeit.')
    ap.add_argument('--warm-start', type=Path,
                    help='Vorhandene Gewichte und Eingabeskalierung für Feintraining übernehmen.')
    ap.add_argument('--far-only', action='store_true',
                    help='Beim Feintraining nur die Ausgänge für 60 und 80 ms verändern.')
    ap.add_argument('--h1', type=int, default=96)
    ap.add_argument('--h2', type=int, default=48)
    ap.add_argument('--near', action='store_true',
                    help='Gewichtet die kurzen Horizonte (10 bis 40 ms) statt 60 ms.')
    ap.add_argument('--over', type=float, default=1.,
                    help='Faktor für Fehler vor der wahren Position entlang der Bahn.')
    ap.add_argument('--seed', type=int, default=71405)
    ap.add_argument('--rows-train', nargs='*', default=[],
                    help='Export von examples/ink_frames.rs --dump statt der Rohaufnahmen.')
    ap.add_argument('--rows-valid', nargs='*', default=[])
    ap.add_argument('--drop', nargs='*', default=[],
                    help='Merkmalsbereiche für Versuche auf null setzen, z.B. 64:76.')
    a=ap.parse_args(); a.out.mkdir(parents=True,exist_ok=True)
    if a.far_only and not a.warm_start:
        ap.error('--far-only erfordert --warm-start')
    if a.corpus:
        corpus=json.loads(a.corpus.read_text(encoding='utf-8'))
        a.train=[r['file'] for r in corpus['recordings'] if r['status']=='included']
        for r in corpus['recordings']:
            if r['status']=='included' and hashlib.sha256(Path(r['file']).read_bytes()).hexdigest()!=r['sha256']:
                raise ValueError('Korpus-Pruefsumme stimmt nicht: '+r['file'])
    if not a.train and not a.rows_train:
        ap.error('--train, --corpus oder --rows-train mit Daten erforderlich')
    selection_scope='independent_validation' if a.valid and not set(a.valid)&set(a.train) else 'training_resubstitution'
    if not a.valid:
        a.valid=a.train
    if a.rows_train:
        tr,va=rows_dataset(a.rows_train),rows_dataset(a.rows_valid or a.rows_train)
        selection_scope='independent_validation' if a.rows_valid else 'training_resubstitution'
    else:
        tr,va=dataset(a.train),dataset(a.valid)
    for part in a.drop:
        lo,hi=(int(v) for v in part.split(':'))
        tr['x'][:,lo:hi]=0.; va['x'][:,lo:hi]=0.
    if a.warm_start:
        mean, std, params = read_model(a.warm_start)
        if selection_scope == 'independent_validation':
            selection_scope = 'validation_outside_finetune_check_pretraining'
    else:
        mean, std = tr['x'].mean(0), np.maximum(tr['x'].std(0),.1)
        params = []
    x=np.clip((tr['x']-mean)/std,-8,8).astype(np.float32)
    vx=np.clip((va['x']-mean)/std,-8,8).astype(np.float32)
    target=np.clip(tr['y'],-8,8).astype(np.float32)
    triples=np.where((tr['ids'][2:,0]==tr['ids'][:-2,0]) & (tr['ids'][2:,1]==tr['ids'][:-2,1]+2))[0]+2
    # Mild weighting in mm: slow small handwriting stays relevant, so do fast outliers.
    weight=np.clip(tr['scale']**.7,.4,8).astype(np.float32)
    weight/=weight.mean()
    horizons = np.array([1.35, 1.25, 1.10, 1., 1.35, .55], dtype=np.float32).repeat(2)
    if a.near:
        horizons = np.array([1.6, 1.6, 1.3, 1., .45, .2], dtype=np.float32).repeat(2)
    rng=np.random.default_rng(a.seed)
    sizes=[x.shape[1],a.h1,a.h2,12]
    if not params:
        for i,j in zip(sizes[:-1],sizes[1:]):
            params += [(rng.normal(size=(i,j))*np.sqrt(1/i)).astype(np.float32), np.zeros(j,np.float32)]
        params[-2] *= .05
    fitting = [params[-2][:, 8:], params[-1][8:]] if a.far_only else params
    prior = [p.copy() for p in fitting] if a.warm_start else None
    m=[np.zeros_like(p) for p in fitting]; v=[p.copy() for p in m]
    best,best_loss=None,float('inf'); step=0
    for epoch in range(a.epochs):
        order=rng.permutation(len(x))
        for start in range(0,len(x),512):
            base_ix=order[start:start+512]
            anchor=rng.choice(triples,size=max(1,len(base_ix)//4))
            seq=np.column_stack((anchor-2,anchor-1,anchor)).ravel()
            ix=np.r_[base_ix,seq] if a.jerk or a.time_consistency else base_ix
            pred,cache=forward(x[ix],params)
            error=pred-target[ix]
            # Huber instead of huge single jumps as the dominant training target.
            grad=np.clip(error,-2,2)*weight[ix,None]/len(ix)
            if a.over != 1.:
                # Running ahead is worse than lagging: weight asymmetrically along the true trajectory.
                truth=(target[ix]+tr['base'][ix]).reshape(-1,6,2)
                along=np.sum(error.reshape(-1,6,2)*truth,axis=2)
                grad*=np.where(along>0,a.over,1.)[:,:,None].repeat(2,axis=2).reshape(-1,12)
            if a.jerk or a.time_consistency:
                # Only penalize the jerk of the PREDICTION ERROR. A correct tight curve is
                # thus not smoothed into a straight line; temporal output filters are not needed.
                e=error[len(base_ix):].reshape(-1,3,6,2)
                rows=ix[len(base_ix):].reshape(-1,3)
                scales=tr['scale'][rows]/tr['scale'][anchor,None]
                angle=tr['heading'][rows]
                c,s=np.cos(angle)[:,:,None],np.sin(angle)[:,:,None]
                ex=e[:,:,:,0]*c-e[:,:,:,1]*s
                ey=e[:,:,:,0]*s+e[:,:,:,1]*c
                gx, gy = np.zeros_like(ex), np.zeros_like(ey)
                if a.jerk:
                    coeff=np.array([1.,-2.,1.])[None,:,None]
                    jx=np.sum(ex*scales[:,:,None]*coeff,axis=1)
                    jy=np.sum(ey*scales[:,:,None]*coeff,axis=1)
                    gx += a.jerk*np.clip(jx,-2,2)[:,None,:]*coeff*scales[:,:,None]
                    gy += a.jerk*np.clip(jy,-2,2)[:,None,:]*coeff*scales[:,:,None]
                if a.time_consistency:
                    temporal = temporal_gradient(ex, ey, scales, tr['pos'][rows])
                    gx += a.time_consistency * temporal[..., 0]
                    gy += a.time_consistency * temporal[..., 1]
                extra=np.stack((gx*c+gy*s,-gx*s+gy*c),axis=-1).reshape(-1,12)
                grad[len(base_ix):] += extra/len(anchor)
            if a.multi_horizon:
                grad *= horizons
            xx,h1,h2=cache
            g3=h2.T@grad; gb3=grad.sum(0)
            if a.far_only:
                gradients = [g3[:, 8:], gb3[8:]]
            else:
                d2=(grad@params[4].T)*(1-h2*h2)
                g2=h1.T@d2; gb2=d2.sum(0)
                d1=(d2@params[2].T)*(1-h1*h1)
                g1=xx.T@d1; gb1=d1.sum(0)
                gradients = [g1, gb1, g2, gb2, g3, gb3]
            step+=1
            rate=(.0002 if prior is not None else .001)*(.2+.8*(1-epoch/max(a.epochs,1)))
            for k,g in enumerate(gradients):
                g += .001*(fitting[k]-prior[k]) if prior is not None else 1e-4*fitting[k]
                m[k]=.9*m[k]+.1*g; v[k]=.999*v[k]+.001*g*g
                fitting[k] -= rate*(m[k]/(1-.9**step))/(np.sqrt(v[k]/(1-.999**step))+1e-8)
        if epoch%10==0 or epoch==a.epochs-1:
            pred=forward(vx,params)[0]+va['base']
            report=metrics(va,pred,60 if a.multi_horizon else 70)
            def quality(r):
                return (r['error_mm']['mean'] + .5*r['overshoot_mm']['mean']
                        + .15*r['tail_second_difference_mm']['mean'])
            score=quality(report)
            if a.multi_horizon:
                # Same real target times for all candidates. Include both short-contact
                # overshoot and lag to avoid rewarding a shorter apparent horizon.
                score += .4*report['interior_lag_mm']['mean']
                for h in (10, 20, 40):
                    short = metrics(va,pred,h)
                    score += .6*(quality(short) + .3*short['short_overshoot_mm']['p95'])
            if a.far_only:
                score += (.35*report['overshoot_mm']['p95']
                          + .3*report['interior_lag_mm']['p95']
                          + .4*report['tail_second_difference_mm']['p95'])
            print(epoch,json.dumps(report),flush=True)
            if score<best_loss:
                best_loss=score; best=[p.copy() for p in params]
    params=best
    manifest=dict(train={p:hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in a.train},
                  rows_train=a.rows_train,rows_valid=a.rows_valid,drop=a.drop,
                  valid=a.valid,test=a.test,sizes=sizes,validation_score=best_loss,selection_scope=selection_scope,
                  feature_version=2,jerk=a.jerk,epochs=a.epochs,seed=a.seed,multi_horizon=a.multi_horizon,
                  near=a.near,over=a.over,
                  time_consistency=a.time_consistency,far_only=a.far_only,
                  warm_start_sha256=hashlib.sha256(a.warm_start.read_bytes()).hexdigest() if a.warm_start else None)
    labelled=[('train',a.rows_train),('valid',a.rows_valid)] if a.rows_train else [('train',a.train),('valid',a.valid),('test',a.test)]
    for label,paths in labelled:
        if paths:
            d=rows_dataset(paths) if a.rows_train else dataset(paths); xx=np.clip((d['x']-mean)/std,-8,8).astype(np.float32)
            predicted = forward(xx,params)[0]+d['base']
            manifest[label+'_metrics']=metrics(d,predicted,60 if a.multi_horizon else 70)
            if a.multi_horizon:
                manifest[label+'_by_horizon']={h:metrics(d,predicted,h) for h in (10,20,40,60)}
    np.savez(a.out/'context-model.npz',mean=mean,std=std,**{f'p{i}':p for i,p in enumerate(params)})
    with (a.out/'context-model.bin').open('wb') as f:
        f.write(struct.pack('<4s5I',b'INK1',*sizes,2))
        for array in [mean,std,*params]: f.write(np.asarray(array,dtype='<f4').tobytes())
    manifest['model_sha256']=hashlib.sha256((a.out/'context-model.bin').read_bytes()).hexdigest()
    (a.out/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(manifest,indent=2),flush=True)


if __name__=='__main__':main()

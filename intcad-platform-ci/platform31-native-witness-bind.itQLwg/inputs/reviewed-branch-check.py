#!/usr/bin/env python3
"""Offline exact-real readback, polynomial + rational Bernstein enclosures."""
from fractions import Fraction as Q
from hashlib import sha256
from math import comb, isqrt
from pathlib import Path
import re
import struct
import sys

assert not sys.flags.optimize
archive = Path(sys.argv[1])
name = "evidence/ssi-operands.raw"
payload = (archive / name).read_bytes()
digest = sha256(payload).hexdigest()
assert digest == "2ea10c51f9717eb9e5a2c93fb02d89ddbc5cdbe8538f5a728176b43683c0b07f"
assert f"{digest}  {name}" in (archive/"SHA256SUMS").read_text().splitlines()
rows = payload.decode().splitlines()
print("raw SHA256", digest)


def get(label):
    row, = [l for l in rows if l.startswith("[ssi-operands] " + label)]
    return row


def bits(row, field):
    m = re.search(rf" {field}=(\[*[0-9a-f]{{16}}[0-9a-f,\[\] ]*)", row)
    assert m
    return [Q.from_float(struct.unpack(">d", bytes.fromhex(h))[0])
            for h in re.findall(r"\b[0-9a-f]{16}\b", m[1])]


def chunks(seq, n):
    assert len(seq) % n == 0
    return [tuple(seq[i:i+n]) for i in range(0, len(seq), n)]


def net(label, ud):
    line = get("net point-ssi-"+label)
    other = get("net two-points-"+label)
    assert f"degree=({ud}, 2) rational=true out_of_bounds=false" in line
    for f in ("u","v","xyzw"):
        assert bits(line, f) == bits(other, f)
    u,v = [bits(line,f) for f in ("u","v")]
    assert u == [u[0]]*(ud+1)+[u[-1]]*(ud+1)
    assert v == [0]*3+[1]*3
    assert bits(get("surface point-ssi-"+label),"natural") == [u[0],0,u[-1],1]
    pts = chunks(chunks(bits(line,"xyzw"),4),3)
    assert len(pts) == ud+1
    return u[0],u[-1],pts


alo,ahi,A = net("ARC",2)
assert bits(get("face id=FaceId(6)"),"domain") == [alo,0,ahi,1]
assert bits(get("point-ssi"),"domains") == [0,0,1,1,alo,0,ahi,1]
assert "extend=[false, false]" in get("point-ssi")
blo,bhi,B = net("BACK",1)
assert (blo,bhi) == (0,1)
cone = get("cone point-ssi-BACK")
assert "swap_uv=true inside_out=false cylinder=false" in cone
(ox,oy,oz),X,Y = chunks(bits(cone,"oxy"),3)
r,angle,bot,height = bits(cone,"radius_angle_height")
assert X == (0,0,1) and Y == (0,1,0) and angle == bot == 0 and oy == -r
assert bits(get("surface point-ssi-BACK"),"step") == [0,0,90,height]
assert all(B[0][j][1:] == B[1][j][1:] for j in range(3))
snap = get("terminal target")
target = bits(snap,"uv")
assert target == bits(get("terminal snapped"),"uv")
assert target[1:] == [1,alo,1]
assert "type=TangentCurve" in snap
prior = get("terminal prior")
assert "type=Crossing" in prior
up,vp,ua,va = bits(prior,"uv")
sp,tp = (ua-alo)/(ahi-alo),1-va
tol, = bits(get("explicit-end-snap"),"tolerance")
assert tol == bits(get("two-points start="),"tol")[0]


class P(dict):
    """Bivariate power coefficients indexed by exponent (s,t)."""
    @staticmethod
    def lift(a):
        return a if isinstance(a,P) else P({(0,0):Q(a)})

    def __add__(a,b):
        b = P.lift(b)
        return P({ij:a.get(ij,0)+b.get(ij,0) for ij in a.keys()|b.keys()})

    __radd__ = __add__

    def __neg__(a):
        return P({ij:-x for ij,x in a.items()})

    def __sub__(a,b):
        return a+-P.lift(b)

    def __rsub__(a,b):
        return P.lift(b)+-a

    def __mul__(a,b):
        b = P.lift(b)
        out = P()
        for (i,j),x in a.items():
            for (k,l),y in b.items():
                out[i+k,j+l]=out.get((i+k,j+l),0)+x*y
        return out

    __rmul__ = __mul__

    def __pow__(a,n):
        assert n>=0
        out=P.lift(1)
        for _ in range(n):
            out=out*a
        return out

    def __call__(a,s,t):
        return sum(x*s**i*t**j for (i,j),x in a.items() if x)

    def compose(a,s,t):
        return sum((x*s**i*t**j for (i,j),x in a.items() if x), P.lift(0))

    def ds(a):
        return P({(i-1,j):i*x for (i,j),x in a.items() if i and x})

    def dt(a):
        return P({(i,j-1):j*x for (i,j),x in a.items() if j and x})

    def bounds(a,s0,s1,t0,t1):
        """Transform power basis on box to tensor Bernstein; bound by hull."""
        p = a.compose(s0+(s1-s0)*s,t0+(t1-t0)*t)
        m = max(i for i,j in p)
        n = max(j for i,j in p)
        bs = [sum(x*Q(comb(k,i),comb(m,i))*Q(comb(l,j),comb(n,j))
                  for (i,j),x in p.items() if i<=k and j<=l and x)
              for k in range(m+1) for l in range(n+1)]
        return min(bs),max(bs)


s,t = P({(1,0):Q(1)}),P({(0,1):Q(1)})


def basis(n,i,x):
    return comb(n,i)*x**i*(1-x)**(n-i)


def homogeneous(net,u,v):
    return [sum(net[i][j][k]*basis(len(net)-1,i,u)*basis(2,j,v)
                for i in range(len(net)) for j in range(3)) for k in range(4)]


x,y,z,w = homogeneous(A,s,1-t)
cy,cz=y-oy*w,z-oz*w
F=cy**2+cz**2-(r*w)**2


def cross(a,b):
    return tuple(a[j]*b[k]-a[k]*b[j] for j,k in ((1,2),(2,0),(0,1)))


def dot(a,b):
    return sum(x*y for x,y in zip(a,b,strict=True))


# Independent conic elimination for the *stored net*, not the STEP position.
cols = [B[0][i][1:] for i in range(3)]
dual = [cross(cols[j],cols[k]) for j,k in ((1,2),(2,0),(0,1))]
det = dot(dual[0],cols[0])
abc = [Q(1,det)*dot(d,(y,z,w)) for d in dual]
a,b,c = abc
# For this inverse basis a=(1-vb)^2, b=2*vb*(1-vb), c=vb^2
# up to a positive common factor. Recover 1-vb as (2a+b)/(2a+2b+2c).
G = (4*a*c-b*b)*Q(-1,2500)


def show(label,*nums):
    print(label, *(f"{float(n):.17g}" for n in nums))


def enclosing(label, lo, hi, digits=32):
    sc=10**digits
    low=(lo*sc)//1
    high=-((-hi*sc)//1)
    print(f"{label}: [{low}, {high}] * 10^-{digits}")


def norm_bounds(seq):
    n = sum(q*q for q in seq)
    f = 10**40
    k = isqrt(n.numerator*f*f//n.denominator)
    return Q(k,f), Q(k+1,f)


xyz = tuple(p(0,0)/w(0,0) for p in (x,y,z))
xb = (ox-height*target[0],oy+r,oz)
prodb = [p(target[0],0) for p in homogeneous(B,s,1-t)]
for label,bp in (("STEP",xb),("net",tuple(p/prodb[-1] for p in prodb[:3]))):
    residual = tuple(p-q for p,q in zip(xyz,bp,strict=True))
    lo,hi=norm_bounds(residual)
    assert 0<lo<=hi<tol
    print(label,"exact endpoint residual vector",residual)
    enclosing(label+" endpoint norm",lo,hi)
    assert Q("2.4200e-16") < lo <= hi < Q("2.4204e-16")
print("base snap tolerance exact",tol)
show("prior normalized s,t",sp,tp)
show("prior F,G",F(sp,tp),G(sp,tp))
show("before normalized s,t",0,1-bits(get("terminal before"),"uv")[-1])
trim = get("curve face-uv-EdgeuseId(55)")
trimpts = chunks(bits(trim,"xyzw"),4)
assert all(p[3]==1 for p in trimpts)
assert trimpts[0][:2] == (alo,1)
for p in trimpts[:4]:
    show("trim first cubic Bernstein (s,t)",(p[0]-alo)/(ahi-alo),1-p[1])
for label,H in (("F",F),("G",G)):
    print(label)
    for i,j in ((0,0),(1,0),(0,1),(2,0),(1,1),(0,2),(2,1),(1,2)):
        show(f"  coeff {i},{j}", H[i,j])
for label,H in (("z_rel",cz),("y_world",y),("a",a),("b",b),("c",c)):
    print(label)
    for i,j in ((0,0),(1,0),(0,1),(2,0),(1,1),(0,2)):
        show(f"  coeff {i},{j}", H[i,j])


def positive(p, ss, tt):
    bounds = p.bounds(*ss,*tt)
    assert bounds[0] > 0, bounds
    return bounds


def negative(p, ss, tt):
    return positive(-p,ss,tt)


def isolate(p,lo,hi,n=60):
    """Signs and caller-proved uniqueness; exact rational bisection."""
    sign = p(lo)>0
    assert p(lo) and p(hi) and (p(hi)>0)!=sign
    for _ in range(n):
        mid=(lo+hi)/2
        fm=p(mid)
        if fm==0:
            return mid,mid
        if (fm>0)==sign:
            lo=mid
        else:
            hi=mid
    return lo,hi


def div_t(p,n):
    assert not any(j<n and z for (i,j),z in p.items())
    return P({(i,j-n):z for (i,j),z in p.items() if z})


T=Q(".053")
S=Q(".027")
delta=Q("1e-14")
zbox=(0,0)
ts=(0,T)
ss=(-S,S)
spos=(0,S)
negative(F.ds().ds(),ss,ts)
negative(F.ds().compose(0,t),zbox,ts)
f0=F.compose(0,t)
f0q=div_t(f0-F[0,0]-F[0,1]*t,2)
L=Q(".0014")
positive(f0q-L,zbox,ts)
assert F[0,0]>0 and F[0,1]**2 < 4*L*F[0,0]
positive(F,(0,Q("1e-17")),(0,Q("1e-17")))
# Bounds on the fixed sides isolate two simple roots of each STEP section:
# strict concavity, F(0,t)>0 and negative outside either side.
for sign in (-1,1):
    negative(F.compose(sign*(Q(1,2)*t+delta),t),zbox,ts)
assert T/2+delta<S
assert sp>0 and 0<tp<T
priorbox=(sp-Q("1e-13"),sp+Q("1e-13"))
for H in F,G:
    assert H(priorbox[0],tp)>0>H(priorbox[1],tp)
    for endpoint in priorbox:
        assert endpoint > 0
show("same ARC-v interior s box",*priorbox)

assert F(0,0)>0
s_end=isolate(lambda u:F(u,0),0,delta)
s_neg_end=isolate(lambda u:F(u,0),-delta,0)
show("STEP t=0 negative-s root (outside ARC domain)",*s_neg_end)
show("STEP t=0 positive-s root",*s_end)
for bound, polish in ((Q("2e-16"),Q("3e-16")),):
    assert bound<s_end[0]<s_end[1]<polish
negative(F.dt(),s_end,zbox)
negative(F.ds(),s_end,zbox)
# Implicit ds/dt = -F_t/F_s < 0 at t=0. ARC has no in-domain t<0.

# BACK rectangle: height strictly interior, and section on circle's first
# quadrant since its exact relative-y and -z are both positive. Prove the
# sign of relative-z after setting t=0 and prove strict growth in t.
positive(w,spos,ts)
positive((ox-height)*(-w)+x,spos,ts)
positive(ox*w-x,spos,ts)
positive(cy,spos,ts)
positive(cz.compose(s,0),spos,zbox)
positive(cz.dt(),spos,ts)

# Actual ARC face, not just the SSI rectangle. Ordered loop [43,59,2,55]
# has upper edge v=1 and the local lower-u wall given by the first cubic
# of use 55.  v below is encoded by t=1-v, hence t increases inward.
loop=get("loopuse id=LoopuseId(12)")
assert "ordered=[EdgeuseId(43), EdgeuseId(59), EdgeuseId(2), EdgeuseId(55)]" in loop
assert "orientation=Same" in get("faceuse id=FaceuseId(12)")
for use,coord,val in ((43,1,0),(59,0,ahi),(2,1,1)):
    p=chunks(bits(get(f"curve face-uv-EdgeuseId({use})"),"xyzw"),4)
    assert all(row[3]==1 and row[coord]==val for row in p)
    other=[row[1-coord] for row in p]
    assert all(v<q for v,q in zip(other,other[1:]))
knots=bits(trim,"knots")
breaks=sorted(set(knots))
assert knots==[breaks[0]]*4+sum(([p]*3 for p in breaks[1:-1]),[])+[breaks[-1]]*4
assert len(trimpts)==3*(len(breaks)-1)+1
assert all(p[1]>q[1] and p[0]<q[0] for p,q in zip(trimpts,trimpts[1:]))
q=s
U=sum(Q(1,ahi-alo)*(p[0]-alo)*basis(3,i,q) for i,p in enumerate(trimpts[:4]))
V=sum((1-p[1])*basis(3,i,q) for i,p in enumerate(trimpts[:4]))
assert V(Q(1,5),0)>T
boxq=(0,Q(1,5))
positive(V.ds(),boxq,zbox)
positive(Q(1,3)*V-U,(Q("1e-18"),boxq[1]),zbox)
assert Q(0)<=U(0,0)<U(boxq[1],0)<S


def count_trim(H,label,sections):
    p=H.compose(U,V)
    # Strict convexity on the relevant q-interval proves at most two zeros.
    # Use coefficient-tail enclosure to avoid huge Bernstein transforms.
    dd=p.ds().ds()
    a0=dd.get((0,0),0)
    lo=a0+sum(min(0,cc)*boxq[1]**i for (i,j),cc in dd.items() if i)
    if lo<=0:
        positive(dd,boxq,zbox)
    out=[]
    for l,h in sections:
        interval=isolate(lambda u:p(u,0),l,h,48)
        ts=V.bounds(*interval,0,0)
        us=U.bounds(*interval,0,0)
        out.append((interval,ts,us))
        show(label+" trim contact q",*interval)
        enclosing(label+" trim contact t",*ts)
        enclosing(label+" trim contact s",*us)
    return p,out


FT, Fcontacts=count_trim(F,"STEP",[(Q(0),Q("3e-15")),(Q("3e-15"),Q("1e-13"))])
assert FT(0,0)>0 and FT(boxq[1],0)>0
assert Fcontacts[-1][1][1]<tp
# As F_s<0 on s>=0, signs +,-,+ on the trim are precisely in, out, in.
print("PASS STEP two ARC face-wall crossings: oriented toward decreasing t, "
      "the prior component exits at the larger t; the small-t in-face piece is disconnected locally.")

# Stored-net cross-check: its negative constant changes even the topology
# in the rectangular chart. F_ss proof pattern, but g0 now has a positive zero.
negative(G.ds().ds(),ss,ts)
negative(G.ds().compose(0,t),zbox,ts)
for sign in (-1,1):
    negative(G.compose(sign*(Q(1,2)*t+delta),t),zbox,ts)
g0=G.compose(0,t)
positive(g0.dt().dt(),zbox,ts)
assert g0(0,0)<0<g0(0,T)
rect_g=isolate(lambda q:g0(0,q),Q("9e-9"),Q("1e-8"))
show("net rectangle contact t at s=0",*rect_g)
GT,Gcontacts=count_trim(G,"net",[(Q("1e-8"),Q("1e-7"))])
assert GT(0,0)<0<GT(boxq[1],0)
assert rect_g[1]<Gcontacts[0][1][0]<tp
positive(c,spos,ts)
assert all(B[0][j][0] > Q(".9")*B[0][j][3] and
           B[1][j][0]<-Q(".3")*B[1][j][3] for j in range(3))
positive(Q(".9")*w-x,spos,ts)
positive(x+Q(".3")*w,spos,ts)
Wedge = s*(Q(1,2)*t+delta)
positive(b.compose(Wedge,t),(0,1),(rect_g[0],T))

# Real-arithmetic model of the native BACK polar chart, not a bound on
# evaluation in binary64. cone_iso_curve builds the sweep circle from
# the u=0 isocurve; its circle-axis projection changes only x, so the
# centered yz polar curve has the archived row's yz coefficients.
byy,bzz,bww = homogeneous(B,0,1-t)[1:]
PY,PZ = byy-oy*bww, bzz-oz*bww
assert PZ(0,0)==0 and PY(0,0)>0
assert PY(0,1)==0
polar_deriv=PZ.dt()*PY-PZ*PY.dt()
positive(polar_deriv,zbox,(0,1))
positive(PY,zbox,(0,Q(".9999")))
assert PZ(0,1)>0 and PY(0,1)==0
tau=Q.from_float(1e-12)
cut=PZ(0,tau)/PY(0,tau)
show("real polar chart limiting z/y ratio (open interior side)",cut)
# The endpoint band maps to 90 deg, so has ratio zero. All geometrical
# cylinder roots here have positive z/y. The unbanded part has ratio >cut.
assert cz.bounds(0,Q("1e-12"),0,Q("1e-13"))[1] < cut*cy.bounds(0,Q("1e-12"),0,Q("1e-13"))[0]
LW=Q(".35")*t
tstart=Q("1e-13")
positive(F.compose(LW,t),zbox,(tstart,T))
Wedge=LW+s*(Q(".15")*t+delta)
for sign in (-1,1):
    negative((F.ds()+sign*F.dt()).compose(Wedge,t),(0,1),(tstart,T))
Nrt=cz.dt()*cy-cz*cy.dt()
Nrs=cz.ds()*cy-cz*cy.ds()
for sign in (-1,1):
    positive(Nrt+sign*Nrs,spos,ts)
# Thus |s'|<1 and d(cz/cy)/dt>0 on the single positive root for t>=1e-13.


def product_bounds(a,b):
    vals=[p*q for p in a for q in b]
    return min(vals),max(vals)


def quotient_bounds(a,b):
    assert b[0]*b[1]>0
    return product_bounds(a,(1/b[1],1/b[0]))


def root_on_step_section(tq,lower=0,upper=None):
    if upper is None:
        upper=tq/2+delta
    return isolate(lambda u:F(u,tq),lower,upper)


cut_tb=(Q("9.980e-13"),Q("9.981e-13"))
for tq,sign in zip(cut_tb,(-1,1),strict=True):
    near=root_on_step_section(tq)
    positive(sign*(cz-cut*cy),near,(tq,tq))
show("polar chart branch lower t cut bracket",*cut_tb)
assert cut_tb[0]>Fcontacts[-1][1][1]
print("PASS real-arithmetic endpoint-band model (inherited polar iso) loses BACK-chart continuation "
      "before either smooth STEP face-wall crossing.")

# Narrow same-section interior root boxes translated back to both archived
# UV charts, and against the archived 3D point/direction. A unique exact root
# is identified near the archived row, not asserted at its rounded UVs.
tbox=(tp,tp)
pp=root_on_step_section(tp,*priorbox)
bs=(Q(1)-vp-Q("1e-13"),Q(1)-vp+Q("1e-13"))
for n,sign in zip(bs,(1,-1),strict=True):
    ratio=PZ(0,n)/PY(0,n)
    positive(sign*(cz-ratio*cy),pp,tbox)
uxbounds=quotient_bounds((ox*w-x).bounds(*pp,*tbox),(height*w).bounds(*pp,*tbox))
assert up-Q("1e-13") < uxbounds[0] <= uxbounds[1] < up+Q("1e-13")
priorxyz=bits(prior,"xyz")
for p,v0 in zip((x,y,z),priorxyz,strict=True):
    box=(p-v0*w).bounds(*pp,*tbox)
    assert max(map(abs,box)) < Q("1e-14")*w.bounds(*pp,*tbox)[0]
assert bits(prior,"duv")[-1]>0
dsdt=quotient_bounds(tuple(-v for v in reversed(F.dt().bounds(*pp,*tbox))),
                     F.ds().bounds(*pp,*tbox))
assert 0<dsdt[0]<dsdt[1]
kxyz=bits(prior,"dxyz")
orient=sum(k*(p.ds()*w-p*w.ds()) for k,p in zip(kxyz,(x,y,z),strict=True))
orient_t=sum(k*(p.dt()*w-p*w.dt()) for k,p in zip(kxyz,(x,y,z),strict=True))
proj=product_bounds(orient.bounds(*pp,*tbox),dsdt)
assert proj[1]+orient_t.bounds(*pp,*tbox)[1]<0
show("prior BACK-u interval",*uxbounds)
show("prior BACK-(1-v) enclosure",*bs)
show("prior exact root normalized ARC s",*pp)
print("PASS same-ARC-v interior crossing box; decreasing t aligns with archived direction.")


def displacement(label,sbox,tbox,ref):
    wb=w.bounds(*sbox,*tbox)
    d=[quotient_bounds((p-refi*w).bounds(*sbox,*tbox),wb)
       for p,refi in zip((x,y,z),ref,strict=True)]
    dmin=[0 if lo<=0<=hi else min(abs(lo),abs(hi)) for lo,hi in d]
    dmax=[max(abs(lo),abs(hi)) for lo,hi in d]
    lo=norm_bounds(dmin)[0]
    hi=norm_bounds(dmax)[1]
    assert 0<lo<=hi<tol
    enclosing(label,lo,hi)


snapxyz=bits(snap,"xyz")
for label,contact in (("STEP face departure",Fcontacts[-1]),("net face departure",Gcontacts[0])):
    _,tb,sb=contact
    displacement(label+" to archived xyz",sb,tb,snapxyz)
displacement("STEP t=0 root to archived xyz",s_end,zbox,snapxyz)
cut_sb=(Q(".35")*cut_tb[0],Q(".5")*cut_tb[1]+delta)
displacement("STEP polar cutoff closure to archived xyz",cut_sb,cut_tb,snapxyz)
before=get("terminal before")
before_uv=bits(before,"uv")
assert before_uv[2]==alo
t_before_ref=1-before_uv[3]
before_root=root_on_step_section(t_before_ref)
enclosing("same ARC-v exact root s beside terminal-before",*before_root)
assert before_root[0]>Q("6e-7")
f_before=F(0,t_before_ref)/w(0,t_before_ref)**2
radial_excess=tuple(q-r for q in norm_bounds([cy(0,t_before_ref)/w(0,t_before_ref),
                                               cz(0,t_before_ref)/w(0,t_before_ref)]))
assert f_before>0 and radial_excess[0]>0
enclosing("terminal-before ARC radial excess over exact STEP BACK",*radial_excess)
before_xyz=bits(before,"xyz")
before_gap=norm_bounds([u-v for u,v in zip(before_xyz,snapxyz,strict=True)])
assert 0<before_gap[0]<=before_gap[1]<tol
show("archived before-to-target XYZ distance (not a Hermite-gate bound)",*before_gap)

# Replay the geometric part of the snap gate over exact archived inputs.
# Bound tan(ang/2) by elementary alternating-Taylor inequalities.
tprior,ang0,_=bits(prior,"t_angle_deviation")
tbefore,ang1,_=bits(before,"t_angle_deviation")
dt=tbefore-tprior
ang=max(ang0,ang1)/2
assert dt>0 and 0<ang<1
tan_lo=ang-ang**3/6
tan_hi=ang/(1-ang**2/2)
assert tan_lo>Q(".001")
accept=(tol/tan_hi,tol/tan_lo)
enclosing("angle-expanded geometric snap tolerance",*accept)


def hermite(obj, deriv):
    return [p0+d0*dt*s+(-3*p0-2*d0*dt+3*p1-d1*dt)*s**2+
            (2*p0+d0*dt-2*p1+d1*dt)*s**3
            for p0,d0,p1,d1 in zip(bits(prior,obj),bits(prior,deriv),
                                    bits(before,obj),bits(before,deriv),strict=True)]


H=hermite("xyz","dxyz")
D=sum((h-ref)**2 for h,ref in zip(H,snapxyz,strict=True))
D1=D.ds()
positive(D1.ds(),(0,1),zbox)
if D1(1,0)<=0:
    qmin=(Q(1),Q(1))
else:
    assert D1(0,0)<0
    qmin=isolate(lambda u:D1(u,0),0,1)
enclosing("exact Hermite closest parameter",*qmin)
lo2,hi2=D.bounds(*qmin,0,0)
assert 0<lo2<=hi2<accept[0]**2


def sqroot_interval(lo,hi):
    f=10**40
    def floor(q):
        return isqrt(q.numerator*f*f//q.denominator)
    return Q(floor(lo),f),Q(floor(hi)+1,f)


enclosing("exact Hermite minimum distance",*sqroot_interval(lo2,hi2))
negative(dot(bits(snap,"dxyz"),[p.ds() for p in H]),qmin,zbox)
# The 3D boxes overlap already at before. In UV, each exact hull contains
# both segment endpoints, so take the smaller expansion implied by them.
assert before_gap[1] < 2*accept[0]
for a0,a1,q in zip(bits(prior,"uv"),bits(before,"uv"),target,strict=True):
    a0,a1=sorted((a0,a1))
    assert a0-(a1-a0)<=q<=a1+(a1-a0)
print("PASS exact-input Hermite proximity/UV/orientation tests; not a native solver replay")
print("PASS all exact-real checks; no floating-evaluation accuracy claim")

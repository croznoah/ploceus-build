#!/usr/bin/env python3
"""More STEP import fixtures, written while verifying the dialect work: constructs the first
set did not cover, each around a solid with a closed-form volume.

  ball_seam              a whole ball, one face bounded by its seam written twice (Open CASCADE)
  ball_vloop             a whole ball, one face bounded by a VERTEX_LOOP
  ball_tilt_noseam       a ball cut by a tilted plane, the sphere face with no seam (Parasolid)
  cyl_noseam_in          a cylinder in inches, its side bounded by two circles, no seam (Parasolid)
  tube_noseam            a tube, both round faces without seams, some circles in two halves
  frustum_noseam         a narrowing frustum in metres, no seam, the cone's axis pointing down
  plate_hole_noseam      a plate with a through hole whose face has no seam
  tube_offset_bore       a tube whose bore is an OFFSET_SURFACE of the outer cylinder (negative)
  surf_model_mixed       a SHELL_BASED_SURFACE_MODEL with a closed shell and an open one
  asm_rot                one part placed twice at the same origin, turned +90 and -90 degrees
  frustum_deg            a cone whose semi-angle is in degrees (CONVERSION_BASED_UNIT)
  torus_sor_offaxis      a torus as a SURFACE_OF_REVOLUTION about an axis off the origin
  bead_noseam            a ball with a bore along z, the sphere band and bore with no seams
  bead_x_noseam          the same bored along x, so the band goes round an axis that is not the
                         sphere's own
  bead_x_seam            the x-bored ball with its seams written (a meridian about x)
  ball_side_cut          a ball cut by the plane x = 5, the bigger part kept: the sphere face
                         covers both poles of the sphere's own axis
  cone_offset            a frustum whose side is an OFFSET_SURFACE of a narrower cone
  torus_offset           a whole torus as an OFFSET_SURFACE of a thinner torus, no edges at all
  box_gap_2mm            a box with one corner written 2 mm off its edges: refused, not mended

Writes NAME.step, NAME.vol (and NAME.heal, NAME.solids) into the folder given (default
crates/ploceus-kernel/tests/dialects).

    python3 agent-eval/tools/step_verify_fixtures.py
"""
import math, os, sys
PI = math.pi
class S:
    def __init__(s, unit="mm"):
        s.l=[]; s.n=0; s.unit=unit
    def a(s, t):
        s.n+=1; s.l.append("#%d=%s;"%(s.n,t)); return "#%d"%s.n
    def pt(s,p): return s.a("CARTESIAN_POINT('',(%r,%r,%r))"%tuple(float(x) for x in p))
    def d(s,v): return s.a("DIRECTION('',(%r,%r,%r))"%tuple(float(x) for x in v))
    def ax(s,o,z=(0,0,1),x=(1,0,0)): return s.a("AXIS2_PLACEMENT_3D('',%s,%s,%s)"%(s.pt(o),s.d(z),s.d(x)))
    def v(s,p): return s.a("VERTEX_POINT('',%s)"%s.pt(p))
    def line(s,p,dv): return s.a("LINE('',%s,%s)"%(s.pt(p), s.a("VECTOR('',%s,1.)"%s.d(dv))))
    def ec(s,v0,v1,c,same=True): return s.a("EDGE_CURVE('',%s,%s,%s,%s)"%(v0,v1,c,".T." if same else ".F."))
    def oe(s,e,f=True): return s.a("ORIENTED_EDGE('',*,*,%s,%s)"%(e,".T." if f else ".F."))
    def loop(s,oes): return s.a("EDGE_LOOP('',(%s))"%",".join(oes))
    def face(s,loops,surf,sense=True):
        bs=[]
        for i,(l,outer) in enumerate(loops):
            bs.append(s.a("%s('',%s,.T.)"%("FACE_OUTER_BOUND" if outer else "FACE_BOUND", l)))
        return s.a("ADVANCED_FACE('',(%s),%s,%s)"%(",".join(bs),surf,".T." if sense else ".F."))
    def text(s, items_fn=None, schema="AUTOMOTIVE_DESIGN"):
        return s.l
def wrap(s, solids, schema="AUTOMOTIVE_DESIGN", unit="mm"):
    body="\n".join(s.l)
    n=s.n
    extra=[]
    def a(t):
        nonlocal n; n+=1; extra.append("#%d=%s;"%(n,t)); return "#%d"%n
    if unit=="mm": u=a("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))")
    elif unit=="m": u=a("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.))")
    elif unit=="in":
        mm=a("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))")
        mw=a("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),%s)"%mm)
        de=a("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)")
        u=a("(CONVERSION_BASED_UNIT('INCH',%s)LENGTH_UNIT()NAMED_UNIT(%s))"%(mw,de))
    ang=a("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))")
    sa=a("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())")
    ctx=a("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((%s,%s,%s))REPRESENTATION_CONTEXT('',''))"%(u,ang,sa))
    a("ADVANCED_BREP_SHAPE_REPRESENTATION('',(%s),%s)"%(",".join(solids),ctx))
    return "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('x','2024',(''),(''),'','','');\nFILE_SCHEMA(('%s'));\nENDSEC;\nDATA;\n%s\n%s\nENDSEC;\nEND-ISO-10303-21;\n"%(schema,body,"\n".join(extra))

out = {}
import math, sys
PI=math.pi
def box(s, lo, hi, sense=True):
    x0,y0,z0=lo; x1,y1,z1=hi
    P=[(x,y,z) for z in (z0,z1) for y in (y0,y1) for x in (x0,x1)]
    V=[s.v(p) for p in P]
    E={}
    def edge(i,j):
        if (i,j) in E: return E[(i,j)],True
        if (j,i) in E: return E[(j,i)],False
        pi,pj=P[i],P[j]; dv=tuple(b-a for a,b in zip(pi,pj)); L=math.sqrt(sum(c*c for c in dv)); dv=tuple(c/L for c in dv)
        E[(i,j)]=s.ec(V[i],V[j],s.line(pi,dv)); return E[(i,j)],True
    # faces as ccw vertex index lists seen from outside
    F=[((0,2,3,1),(0,0,-1),z0),((4,5,7,6),(0,0,1),z1),((0,1,5,4),(0,-1,0),y0),((2,6,7,3),(0,1,0),y1),((0,4,6,2),(-1,0,0),x0),((1,3,7,5),(1,0,0),x1)]
    faces=[]
    for idx,n,_ in F:
        oes=[]
        for k in range(4):
            e,f=edge(idx[k],idx[(k+1)%4]); oes.append(s.oe(e,f))
        o=P[idx[0]]
        xd=(1,0,0) if abs(n[0])<0.5 else (0,1,0)
        pl=s.a("PLANE('',%s)"%s.ax(o,n,xd))
        faces.append(s.face([(s.loop(oes),True)],pl))
    sh=s.a("CLOSED_SHELL('',(%s))"%",".join(faces))
    return s.a("MANIFOLD_SOLID_BREP('',%s)"%sh), faces, sh


# 1. full sphere, seam written twice (OCC style), r=7
s=S(); r=7.
N=s.v((0,0,r)); So=s.v((0,0,-r))
c=s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,0),(0,-1,0),(0,0,-1)),r))  # from S (t=0) through +x to N
seam=s.ec(So,N,c)
sph=s.a("SPHERICAL_SURFACE('',%s,%r)"%(s.ax((0,0,0)),r))
f=s.face([(s.loop([s.oe(seam,True),s.oe(seam,False)]),True)],sph)
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s))"%f))
out["ball_seam"]=(wrap(s,[sol]),4/3*PI*r**3)
# 2. full sphere with a VERTEX_LOOP
s=S(); N=s.v((0,0,r))
sph=s.a("SPHERICAL_SURFACE('',%s,%r)"%(s.ax((0,0,0)),r))
vl=s.a("VERTEX_LOOP('',%s)"%N)
f=s.face([(vl,True)],sph)
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s))"%f))
out["ball_vloop"]=(wrap(s,[sol]),4/3*PI*r**3)
# 3. tilted cut of a ball, no seam (Parasolid style). r=10, plane normal n=(1,0,1)/sqrt2 through (0,0,-3); keep centre side
s=S(); R=10.; n=(1/math.sqrt(2),0,1/math.sqrt(2)); dd=3/math.sqrt(2); foot=(-1.5,0,-1.5); rho=math.sqrt(R*R-dd*dd)
vp=s.v((foot[0],rho,foot[2]))
circ=s.a("CIRCLE('',%s,%r)"%(s.ax(foot,n,(0,1,0)),rho))
e=s.ec(vp,vp,circ)
sph=s.a("SPHERICAL_SURFACE('',%s,%r)"%(s.ax((0,0,0)),R))
# sphere face: kept part is on the +n side? centre has n.p=0 > -3/sqrt2 so keep n.p >= -dd side. Circle runs ccw about n; for the sphere face (outside normal) boundary seen from outside the kept cap... loop orientation: material to left when viewed from outward normal. Use edge reversed on sphere, forward on plane (plane normal -n outward).
fs=s.face([(s.loop([s.oe(e,True)]),True)],sph)
pl=s.a("PLANE('',%s)"%s.ax(foot,tuple(-c for c in n),(0,1,0)))
fp=s.face([(s.loop([s.oe(e,False)]),True)],pl)
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s,%s))"%(fs,fp)))
h=R-dd
out["ball_tilt_noseam"]=(wrap(s,[sol]),4/3*PI*R**3-PI*h*h*(3*R-h)/3)
# 4. seamless cylinder (Parasolid), r=4 h=10, inch units -> volume in mm^3
s=S(); rc=4.; hc=10.
vb=s.v((rc,0,0)); vt=s.v((rc,0,hc))
cb=s.ec(vb,vb,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,0)),rc)))
ct=s.ec(vt,vt,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,hc)),rc)))
cyl=s.a("CYLINDRICAL_SURFACE('',%s,%r)"%(s.ax((0,0,0)),rc))
fc=s.face([(s.loop([s.oe(cb,True)]),True),(s.loop([s.oe(ct,False)]),False)],cyl)
f0=s.face([(s.loop([s.oe(cb,False)]),True)],s.a("PLANE('',%s)"%s.ax((0,0,0),(0,0,-1))))
f1=s.face([(s.loop([s.oe(ct,True)]),True)],s.a("PLANE('',%s)"%s.ax((0,0,hc))))
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s,%s,%s))"%(fc,f0,f1)))
out["cyl_noseam_in"]=(wrap(s,[sol],unit="in"),PI*rc*rc*hc*25.4**3)
# 5. tube: outer cylinder r=6, inner bore as OFFSET_SURFACE of outer cylinder by -2.5 (r=3.5), h=8, seams
s=S(); ro=6.; ri=3.5; ht=8.
def ring(z, rad):
    v=s.v((rad,0,z)); return v, s.ec(v,v,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,z)),rad)))
vob,eob=ring(0,ro); vot,eot=ring(ht,ro); vib,eib=ring(0,ri); vit,eit=ring(ht,ri)
so=s.ec(vob,vot,s.line((ro,0,0),(0,0,1))); si=s.ec(vib,vit,s.line((ri,0,0),(0,0,1)))
cylo=s.a("CYLINDRICAL_SURFACE('',%s,%r)"%(s.ax((0,0,0)),ro))
off=s.a("OFFSET_SURFACE('',%s,-2.5,.F.)"%cylo)
fo=s.face([(s.loop([s.oe(eob,True),s.oe(so,True),s.oe(eot,False),s.oe(so,False)]),True)],cylo)
fi=s.face([(s.loop([s.oe(eib,False),s.oe(si,True),s.oe(eit,True),s.oe(si,False)]),True)],off,False)
fb=s.face([(s.loop([s.oe(eob,False)]),True),(s.loop([s.oe(eib,True)]),False)],s.a("PLANE('',%s)"%s.ax((0,0,0),(0,0,-1))))
ft=s.face([(s.loop([s.oe(eot,True)]),True),(s.loop([s.oe(eit,False)]),False)],s.a("PLANE('',%s)"%s.ax((0,0,ht))))
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s,%s,%s,%s))"%(fo,fi,fb,ft)))
out["tube_offset_bore"]=(wrap(s,[sol]),PI*(ro*ro-ri*ri)*ht)
# 6. a box, a gap 5e-3 between duplicate vertices -> expect plain refusal or heal
# 7. surface model: closed box shell + an open single face shell
s=S(); b,faces,sh=box(s,(0,0,0),(10,10,10))
s.l=[l for l in s.l if "MANIFOLD_SOLID_BREP" not in l]
vq=[s.v(p) for p in [(20,0,0),(30,0,0),(30,10,0),(20,10,0)]]
qs=[(20,0,0),(30,0,0),(30,10,0),(20,10,0)]
es=[]
for k in range(4):
    a_,b_=qs[k],qs[(k+1)%4]; dv=tuple(y-x for x,y in zip(a_,b_)); L=math.sqrt(sum(c*c for c in dv))
    es.append(s.oe(s.ec(vq[k],vq[(k+1)%4],s.line(a_,tuple(c/L for c in dv)))))
fq=s.face([(s.loop(es),True)],s.a("PLANE('',%s)"%s.ax((20,0,0))))
osh=s.a("OPEN_SHELL('',(%s))"%fq)
csh=s.a("OPEN_SHELL('',(%s))"%",".join(faces))
sbsm=s.a("SHELL_BASED_SURFACE_MODEL('',(%s,%s))"%(csh,osh))
out["surf_model_mixed"]=(wrap(s,[sbsm]),1000.)
import math
PI=math.pi

# A. assembly: one box part placed twice, rotated +90 and -90 about x, same origin
s=S(); b,_,_=box(s,(0,5,0),(10,15,10))
body="\n".join(s.l); n=s.n; ex=[]
def a(t):
    global n; n+=1; ex.append("#%d=%s;"%(n,t)); return "#%d"%n
def pt(p): return a("CARTESIAN_POINT('',(%r,%r,%r))"%tuple(map(float,p)))
def d(v): return a("DIRECTION('',(%r,%r,%r))"%tuple(map(float,v)))
def ax(o,z,x): return a("AXIS2_PLACEMENT_3D('',%s,%s,%s)"%(pt(o),d(z),d(x)))
u=a("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))")
ang=a("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))")
ctx=a("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((%s,%s))REPRESENTATION_CONTEXT('',''))"%(u,ang))
id0=ax((0,0,0),(0,0,1),(1,0,0))
part=a("ADVANCED_BREP_SHAPE_REPRESENTATION('part',(%s,%s),%s)"%(b,id0,ctx))
pa=ax((0,0,0),(0,0,1),(1,0,0)); p1=ax((0,0,0),(0,-1,0),(1,0,0)); p2=ax((0,0,0),(0,1,0),(1,0,0))
asm=a("SHAPE_REPRESENTATION('asm',(%s,%s,%s),%s)"%(pa,p1,p2,ctx))
for p in (p1,p2):
    t=a("ITEM_DEFINED_TRANSFORMATION('','',%s,%s)"%(id0,p))
    a("(REPRESENTATION_RELATIONSHIP('','',%s,%s)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(%s)SHAPE_REPRESENTATION_RELATIONSHIP())"%(part,asm,t))
txt="ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('x','2024',(''),(''),'','','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 1 1 4 }'));\nENDSEC;\nDATA;\n"+body+"\n"+"\n".join(ex)+"\nENDSEC;\nEND-ISO-10303-21;\n"
out["asm_rot"]=(txt,2000.)
# B. frustum with cone semi-angle in degrees (CONVERSION_BASED_UNIT DEGREE)
s=S(); r0=5.; hh=6.; al=20.; r1=r0+hh*math.tan(math.radians(al))
vb=s.v((r0,0,0)); vt=s.v((r1,0,hh))
cb=s.ec(vb,vb,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,0)),r0)))
ct=s.ec(vt,vt,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,hh)),r1)))
sl=math.hypot(r1-r0,hh); seam=s.ec(vb,vt,s.line((r0,0,0),((r1-r0)/sl,0,hh/sl)))
cone=s.a("CONICAL_SURFACE('',%s,%r,%r)"%(s.ax((0,0,0)),r0,al))
fc=s.face([(s.loop([s.oe(cb,True),s.oe(seam,True),s.oe(ct,False),s.oe(seam,False)]),True)],cone)
f0=s.face([(s.loop([s.oe(cb,False)]),True)],s.a("PLANE('',%s)"%s.ax((0,0,0),(0,0,-1))))
f1=s.face([(s.loop([s.oe(ct,True)]),True)],s.a("PLANE('',%s)"%s.ax((0,0,hh))))
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s,%s,%s))"%(fc,f0,f1)))
t=wrap(s,[sol])
# swap radian unit for degrees
t=t.replace("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))","(CONVERSION_BASED_UNIT('DEGREE',#9001)NAMED_UNIT(#9002)PLANE_ANGLE_UNIT())")
t=t.replace("ENDSEC;\nEND","#9000=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n#9001=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.0174532925199433),#9000);\n#9002=DIMENSIONAL_EXPONENTS(0.,0.,0.,0.,0.,0.,0.);\nENDSEC;\nEND")
out["frustum_deg"]=(t,PI*hh/3*(r0*r0+r0*r1+r1*r1))
# C. torus as SURFACE_OF_REVOLUTION of a circle about an axis off-origin (axis through (3,4,0) along z), R=8, r=2
s=S(); R=8.; rr=2.; C=(3.,4.,0.)
prof=s.a("CIRCLE('',%s,%r)"%(s.ax((C[0]+R,C[1],0),(0,-1,0),(1,0,0)),rr))
axl=s.a("AXIS1_PLACEMENT('',%s,%s)"%(s.pt(C),s.d((0,0,1))))
sor=s.a("SURFACE_OF_REVOLUTION('',%s,%s)"%(prof,axl))
v=s.v((C[0]+R+rr,C[1],0))
e_prof=s.ec(v,v,prof)
e_ring=s.ec(v,v,s.a("CIRCLE('',%s,%r)"%(s.ax(C),R+rr)))
f=s.face([(s.loop([s.oe(e_ring,True),s.oe(e_prof,True),s.oe(e_ring,False),s.oe(e_prof,False)]),True)],sor)
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s))"%f))
out["torus_sor_offaxis"]=(wrap(s,[sol]),2*PI*PI*R*rr*rr)
import math
PI=math.pi

# seamless tube (both cylinders seamless), r 6 / 3.5, h 8
s=S(); ro=6.; ri=3.5; ht=8.
def ring(z, rad, split=False):
    if not split:
        v=s.v((rad,0,z)); return [s.ec(v,v,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,z)),rad)))]
    va=s.v((rad,0,z)); vb=s.v((-rad,0,z)); c=s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,z)),rad))
    return [s.ec(va,vb,c), s.ec(vb,va,c)]
ob=ring(0,ro); ot=ring(ht,ro,True); ib=ring(0,ri,True); it=ring(ht,ri)
def L(es,f): 
    oes=[s.oe(e,f) for e in es]
    return s.loop(oes if f else oes[::-1])
cylo=s.a("CYLINDRICAL_SURFACE('',%s,%r)"%(s.ax((0,0,0)),ro))
cyli=s.a("CYLINDRICAL_SURFACE('',%s,%r)"%(s.ax((0,0,0)),ri))
fo=s.face([(L(ob,True),True),(L(ot,False),False)],cylo)
fi=s.face([(L(ib,False),True),(L(it,True),False)],cyli,False)
fb=s.face([(L(ob,False),True),(L(ib,True),False)],s.a("PLANE('',%s)"%s.ax((0,0,0),(0,0,-1))))
ft=s.face([(L(ot,True),True),(L(it,False),False)],s.a("PLANE('',%s)"%s.ax((0,0,ht))))
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s,%s,%s,%s))"%(fo,fi,fb,ft)))
out["tube_noseam"]=(wrap(s,[sol]),PI*(ro*ro-ri*ri)*ht)
# seamless frustum r0=5 -> r1=3 over h=4, cone written with radius at frame origin
s=S(); r0=5.; r1=3.; hh=4.
vb=s.v((r0,0,0)); vt=s.v((r1,0,hh))
cb=s.ec(vb,vb,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,0)),r0)))
ct=s.ec(vt,vt,s.a("CIRCLE('',%s,%r)"%(s.ax((0,0,hh)),r1)))
al=math.atan((r0-r1)/hh)
cone=s.a("CONICAL_SURFACE('',%s,%r,%r)"%(s.ax((0,0,0)),r0,al))
# semi-angle positive, radius decreasing along +z: STEP cone opens along +z axis; to narrow, axis must point -z
cone=s.a("CONICAL_SURFACE('',%s,%r,%r)"%(s.ax((0,0,hh),(0,0,-1),(1,0,0)),r1,al))
fc=s.face([(s.loop([s.oe(cb,True)]),True),(s.loop([s.oe(ct,False)]),False)],cone)
f0=s.face([(s.loop([s.oe(cb,False)]),True)],s.a("PLANE('',%s)"%s.ax((0,0,0),(0,0,-1))))
f1=s.face([(s.loop([s.oe(ct,True)]),True)],s.a("PLANE('',%s)"%s.ax((0,0,hh))))
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s,%s,%s))"%(fc,f0,f1)))
out["frustum_noseam"]=(wrap(s,[sol],unit="m"),PI*hh/3*(r0*r0+r0*r1+r1*r1)*1e9)
import math
PI=math.pi
s=S(); x0,y0,z0=0,0,0; x1,y1,z1=20,20,5; hc=(10,10); hr=3.
P=[(x,y,z) for z in (z0,z1) for y in (y0,y1) for x in (x0,x1)]
V=[s.v(p) for p in P]; E={}
def edge(i,j):
    if (i,j) in E: return E[(i,j)],True
    if (j,i) in E: return E[(j,i)],False
    pi,pj=P[i],P[j]; dv=tuple(b-a for a,b in zip(pi,pj)); Ln=math.sqrt(sum(c*c for c in dv)); dv=tuple(c/Ln for c in dv)
    E[(i,j)]=s.ec(V[i],V[j],s.line(pi,dv)); return E[(i,j)],True
hv0=s.v((hc[0]+hr,hc[1],z0)); hv1=s.v((hc[0]-hr,hc[1],z1))
h0=s.ec(hv0,hv0,s.a("CIRCLE('',%s,%r)"%(s.ax((hc[0],hc[1],z0)),hr)))
h1=s.ec(hv1,hv1,s.a("CIRCLE('',%s,%r)"%(s.ax((hc[0],hc[1],z1)),hr)))
F=[((0,2,3,1),(0,0,-1)),((4,5,7,6),(0,0,1)),((0,1,5,4),(0,-1,0)),((2,6,7,3),(0,1,0)),((0,4,6,2),(-1,0,0)),((1,3,7,5),(1,0,0))]
faces=[]
for fi,(idx,n) in enumerate(F):
    oes=[]
    for k in range(4):
        e,f=edge(idx[k],idx[(k+1)%4]); oes.append(s.oe(e,f))
    loops=[(s.loop(oes),True)]
    if fi==0: loops.append((s.loop([s.oe(h0,True)]),False))
    if fi==1: loops.append((s.loop([s.oe(h1,False)]),False))
    xd=(1,0,0) if abs(n[0])<0.5 else (0,1,0)
    faces.append(s.face(loops,s.a("PLANE('',%s)"%s.ax(P[idx[0]],n,xd))))
cyl=s.a("CYLINDRICAL_SURFACE('',%s,%r)"%(s.ax((hc[0],hc[1],0)),hr))
faces.append(s.face([(s.loop([s.oe(h0,False)]),True),(s.loop([s.oe(h1,True)]),False)],cyl,False))
sol=s.a("MANIFOLD_SOLID_BREP('',%s)"%s.a("CLOSED_SHELL('',(%s))"%",".join(faces)))
out["plate_hole_noseam"]=(wrap(s,[sol]),20*20*5-PI*hr*hr*5)

s = S(); b, _, _ = box(s, (0, 0, 0), (20, 20, 5))
out["box_gap_2mm"] = (wrap(s, [b]).replace("CARTESIAN_POINT('',(20.0,20.0,5.0))", "CARTESIAN_POINT('',(22.0,20.0,5.0))", 1), 2000.0)
def bead(axis):
    # A ball R 10 with a bore r 3 along `axis` (z or x); the sphere's own frame is always z.
    s = S(); R = 10.; rb = 3.; zc = math.sqrt(R * R - rb * rb)
    if axis == "z":
        at = lambda u, v, w: (u, v, w); za = (0, 0, 1); xa = (1, 0, 0)
    else:
        at = lambda u, v, w: (w, u, v); za = (1, 0, 0); xa = (0, 1, 0)
    vt = s.v(at(rb, 0, zc)); vb = s.v(at(rb, 0, -zc))
    ct = s.ec(vt, vt, s.a("CIRCLE('',%s,%r)" % (s.ax(at(0, 0, zc), za, xa), rb)))
    cb = s.ec(vb, vb, s.a("CIRCLE('',%s,%r)" % (s.ax(at(0, 0, -zc), za, xa), rb)))
    sph = s.a("SPHERICAL_SURFACE('',%s,%r)" % (s.ax((0, 0, 0)), R))
    cyl = s.a("CYLINDRICAL_SURFACE('',%s,%r)" % (s.ax((0, 0, 0), za, xa), rb))
    fs = s.face([(s.loop([s.oe(cb, True)]), True), (s.loop([s.oe(ct, False)]), False)], sph)
    fc = s.face([(s.loop([s.oe(cb, False)]), True), (s.loop([s.oe(ct, True)]), False)], cyl, False)
    sol = s.a("MANIFOLD_SOLID_BREP('',%s)" % s.a("CLOSED_SHELL('',(%s,%s))" % (fs, fc)))
    return wrap(s, [sol]), 4 / 3 * PI * (R * R - rb * rb) ** 1.5
out["bead_noseam"] = bead("z")
out["bead_x_noseam"] = bead("x")
def bead_x_seam():
    s = S(); R = 10.; rb = 3.; zc = math.sqrt(R * R - rb * rb)
    vt = s.v((zc, rb, 0)); vb = s.v((-zc, rb, 0))
    ct = s.ec(vt, vt, s.a("CIRCLE('',%s,%r)" % (s.ax((zc, 0, 0), (1, 0, 0), (0, 1, 0)), rb)))
    cb = s.ec(vb, vb, s.a("CIRCLE('',%s,%r)" % (s.ax((-zc, 0, 0), (1, 0, 0), (0, 1, 0)), rb)))
    sph = s.a("SPHERICAL_SURFACE('',%s,%r)" % (s.ax((0, 0, 0)), R))
    cyl = s.a("CYLINDRICAL_SURFACE('',%s,%r)" % (s.ax((0, 0, 0), (1, 0, 0), (0, 1, 0)), rb))
    arc = s.ec(vb, vt, s.a("CIRCLE('',%s,%r)" % (s.ax((0, 0, 0), (0, 0, -1), (0, 1, 0)), R)))
    ln = s.ec(vb, vt, s.line((-zc, rb, 0), (1, 0, 0)))
    fs = s.face([(s.loop([s.oe(cb, True), s.oe(arc, True), s.oe(ct, False), s.oe(arc, False)]), True)], sph)
    fc = s.face([(s.loop([s.oe(cb, False), s.oe(ln, True), s.oe(ct, True), s.oe(ln, False)]), True)], cyl, False)
    sol = s.a("MANIFOLD_SOLID_BREP('',%s)" % s.a("CLOSED_SHELL('',(%s,%s))" % (fs, fc)))
    return wrap(s, [sol]), 4 / 3 * PI * (R * R - rb * rb) ** 1.5
def ball_side_cut(d):
    s = S(); R = 10.; rho = math.sqrt(R * R - d * d)
    vp = s.v((d, rho, 0))
    e = s.ec(vp, vp, s.a("CIRCLE('',%s,%r)" % (s.ax((d, 0, 0), (1, 0, 0), (0, 1, 0)), rho)))
    sph = s.a("SPHERICAL_SURFACE('',%s,%r)" % (s.ax((0, 0, 0)), R))
    fs = s.face([(s.loop([s.oe(e, False)]), True)], sph)
    fp = s.face([(s.loop([s.oe(e, True)]), True)], s.a("PLANE('',%s)" % s.ax((d, 0, 0), (1, 0, 0), (0, 1, 0))))
    sol = s.a("MANIFOLD_SOLID_BREP('',%s)" % s.a("CLOSED_SHELL('',(%s,%s))" % (fs, fp)))
    h = R - d
    return wrap(s, [sol]), 4 / 3 * PI * R ** 3 - PI * h * h * (3 * R - h) / 3
out["bead_x_seam"] = bead_x_seam()
out["ball_side_cut"] = ball_side_cut(5.0)
def cone_offset():
    s = S(); r0 = 5.; hh = 6.; al = math.radians(20); r1 = r0 + hh * math.tan(al); d = 1.5
    vb = s.v((r0, 0, 0)); vt = s.v((r1, 0, hh))
    cb = s.ec(vb, vb, s.a("CIRCLE('',%s,%r)" % (s.ax((0, 0, 0)), r0)))
    ct = s.ec(vt, vt, s.a("CIRCLE('',%s,%r)" % (s.ax((0, 0, hh)), r1)))
    sl = math.hypot(r1 - r0, hh); seam = s.ec(vb, vt, s.line((r0, 0, 0), ((r1 - r0) / sl, 0, hh / sl)))
    cone = s.a("CONICAL_SURFACE('',%s,%r,%r)" % (s.ax((0, 0, 0)), r0 - d / math.cos(al), al))
    off = s.a("OFFSET_SURFACE('',%s,%r,.F.)" % (cone, d))
    fc = s.face([(s.loop([s.oe(cb, True), s.oe(seam, True), s.oe(ct, False), s.oe(seam, False)]), True)], off)
    f0 = s.face([(s.loop([s.oe(cb, False)]), True)], s.a("PLANE('',%s)" % s.ax((0, 0, 0), (0, 0, -1))))
    f1 = s.face([(s.loop([s.oe(ct, True)]), True)], s.a("PLANE('',%s)" % s.ax((0, 0, hh))))
    sol = s.a("MANIFOLD_SOLID_BREP('',%s)" % s.a("CLOSED_SHELL('',(%s,%s,%s))" % (fc, f0, f1)))
    return wrap(s, [sol]), PI * hh / 3 * (r0 * r0 + r0 * r1 + r1 * r1)
def torus_offset():
    s = S(); R = 8.
    off = s.a("OFFSET_SURFACE('',%s,1.,.F.)" % s.a("TOROIDAL_SURFACE('',%s,%r,%r)" % (s.ax((0, 0, 0)), R, 1.0)))
    f = s.face([], off)
    sol = s.a("MANIFOLD_SOLID_BREP('',%s)" % s.a("CLOSED_SHELL('',(%s))" % f))
    return wrap(s, [sol]), 2 * PI * PI * R * 4
out["cone_offset"] = cone_offset()
out["torus_offset"] = torus_offset()
REFUSE = {"box_gap_2mm": "gap the reader mends"}
HEAL = {
    "cone_offset": "read exactly",
    "torus_offset": "read exactly",
    "ball_side_cut": "split into 4 pieces",
    "bead_noseam": "2 round faces written without",
    "bead_x_noseam": "2 round faces written without",
    "ball_tilt_noseam": "split into 4 pieces",
    "cyl_noseam_in": "written without a seam edge",
    "tube_noseam": "2 round faces written without",
    "frustum_noseam": "written without a seam edge",
    "plate_hole_noseam": "written without a seam edge",
    "tube_offset_bore": "read exactly",
    "surf_model_mixed": "read as solid|open shell of a surface model",
}
SOLIDS = {"asm_rot": 2}
if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    d = sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, "..", "..", "crates", "ploceus-kernel", "tests", "dialects")
    for k, (t, vol) in out.items():
        open(os.path.join(d, k + ".step"), "w").write(t)
        open(os.path.join(d, k + ".vol"), "w").write(repr(vol) + "\n")
        if k in HEAL:
            open(os.path.join(d, k + ".heal"), "w").write(HEAL[k] + "\n")
        if k in REFUSE:
            open(os.path.join(d, k + ".refuse"), "w").write(REFUSE[k] + "\n")
        if k in SOLIDS:
            open(os.path.join(d, k + ".solids"), "w").write("%d\n" % SOLIDS[k])
        print(k, vol)

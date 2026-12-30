// Offscreen alpha pass for KingfisherPet. Use the same puppet, shared
// waterline and world units as the film. Only the framing is different.
// Broken speckled shell. The seam opens along a single shared serrated rim.
// The cap and lower shell rotate about different pivots as the bird wakes.
void eggPose(float u){
 float split=sm(.31f,.47f,u),emerge=sm(.38f,.79f,u);
 float wobble=.155f*sinf(9*pi*u)*sm(.0f,.17f,u)*sm(.53f,.36f,u);
 float stretch=sm(.73f,.84f,u)*sm(.97f,.84f,u);
 V center=R().rz(wobble).b*.964f;
 for(int sign:{-1,1}){
  bool top=sign>0;
  float angle=wobble+(top?.24f*emerge+.17f*stretch:-.08f*emerge);
  R axis=R().rz(angle);
  V o=center+(top?V{-.25f*emerge,.036f*split+1.005f*emerge+.132f*stretch,-.092f*emerge}:V{0,-.035f*emerge,.07f*emerge});
  surface(192,66,[&](float s,float v){
   float a=s*2*pi,x=10*s;
   float cut=.056f+.32f*(abs((x-floorf(x))-.5f)-.25f)*2+.053f*sinf(a*4);
   float h=mix(cut,sign*pi*.5f,v);
   V d{cosf(h)*sinf(a),sinf(h),cosf(h)*cosf(a)};
   V r{.799f*(1-.105f*d.y),.965f,.789f*(1-.105f*d.y)};
   V p=o+axis*(d*r),n=axis*((d/r).unit());
   float pattern=sin(25*d.y+2*d.x)*cos(23*d.z-3*d.y)*sin(31*d.x);
   float wave=.5f+.5f*sinf(d.z*13+d.x*9+d.y*5);
   V c=mix(V{244,212,173},V{136,211,210},wave*.36f);
   c=mix(c,V{155,90,52},.76f*sm(.76,.89,pattern));
   float crack=sm(.21f,.37f,u)*sm(.016f,0.f,v);
   c=mix(c,V{82,48,32},.83f*crack);
   if(d.z<0 && emerge>0)c=c*(1-.46f*emerge);
   return Vertex{p,shade(p,n,c,.14f)};
  });
 }
 if(split>0){
  A={};A.face=R().ry((12+19*emerge)*rd).rx((6-15*emerge)*rd).rz(-.1f*emerge);
  A.head={0,.943f+.597f*emerge+.044f*stretch,-.27f+.18f*emerge};
  A.blink=sm(.83f,.68f,u);A.frown=sm(.72f,.94f,u)*.78f;A.mouth=.194f*stretch;
  float size=.632f+.368f*sm(.15f,.79f,emerge);
  fur(A.head,heads*size,A.face,368000,3,.116f*size,1);
  if(emerge>.55f){
   for(int s:{-1,1})eyeball(s);
   bill();
  }
 }
}
void valentine(V base,float size,float tilt){
 R axis=R().rz(tilt);
 for(int sign:{-1,1}){
  surface(48,18,[&](float a,float t){
   a*=2*pi;
   float x=powf(abs(sinf(a)),3.f)*(sinf(a)<0?-1:1);
   float y=(13*cosf(a)-5*cosf(2*a)-2*cosf(3*a)-cosf(4*a))/16;
   float h=.31f*sign*sqrtf(1-t*t);
   V p=base+axis*V{x*t*size,y*t*size,h*size};
   V n=axis*V{x*t,y*t,h*4};
   return Vertex{p,shade(p,n.unit(),{249,74,100},.43f)};
  });
 }
}
void worm(float phase,float gulp){
 V o=beaktip-A.face.c*(.066f+.91f*gulp)-A.face.b*.065f;
 for(int s:{-1,1}){
  V start=o;
  for(int i=1;i<=14;i++){
    float k=i/14.f;
    V end=o+V{.18f*k*s+.052f*sinf(phase*2+5*k)*k,-.36f*k*k,.19f*k*s}*(1.f-.85f*gulp);
    V col=mix(V{255,172,124},V{199,83,54},k*.52f+(i%2)*.39f);
    tube(start,end,.041f,.041f,col);
    ball(end,{.041f,.044f,.043f},R(),col,.24f,9);start=end;
  }
 }
}
void actor(string name,float u){
 A={}; acting=true;
 float a=u*2*pi,h=sinf(a),c=cosf(a),p=.5f-.5f*c,curve=sinf(u*pi);
 A.y=1.042f+.027f*h; A.yaw=36; A.hyaw=36; A.pitch=4; A.hpitch=-8+3*c;
 A.frown=.62f; A.hroll=-4;A.open=.028f; float stretch=0,reach=0,offset=0;
 auto beat=[&](float l,float m,float r){return sm(l,m,u)*sm(r,m,u);};
 if(name=="idle"||name=="icon"){
  A.hyaw-=28*beat(.31,.5,.71);A.hroll-=16*beat(.28,.48,.77);
  A.hpitch+=8*beat(.37,.57,.84);A.blink=beat(.768,.817,.868);
  A.frown=.64f+.36f*p;
  if(name=="icon"){A.hyaw=27;A.hpitch=-5;A.hroll=-11;A.frown=.57f;}
 }else if(name=="push"){
  // Feet plant for the crouch before the wings rise. The first airborne
  // upstroke matches fly_0, so it can loop from there without another dip.
  float crouch=beat(-.25f,.32f,.84f),spring=sm(.28f,1.18f,u);
  A.y=1.04f-.147f*crouch+.131f*spring;A.fold=.77f*crouch;
  stretch=-.062f*crouch+.065f*beat(.35f,.76f,1.22f);
  A.pitch=5+15*crouch+40*spring;A.yaw=36+29*spring;
  A.hyaw=45+23*spring;A.hpitch=-5-11*crouch+2*spring;A.hroll=-4+5*spring;
  A.stomp=sm(.60f,1.13f,u);A.open=.058f+.922f*sm(.18f,1.04f,u);
  A.frown=.39f+.33f*crouch;A.blink=.65f*crouch;
  wingFlap=1.49f;airborneBlend=sm(.21f,1.19f,u);
 }else if(name=="settle"){
  // A planted landing. The chest compresses first, the head follows, then
  // the feathers settle back to the original breathing cycle.
  float brake=1-sm(-.42f,.61f,u),dip=1-sm(.0f,.58f,u),recoil=beat(.10f,.46f,.95f);
  A.y=1.042f-.105f*dip+.048f*recoil;A.fold=.54f*dip;
  A.open=.028f+.38f*brake;A.sweep=.12f*brake;
  A.pitch=4+9*dip;A.hpitch=-5+8*dip-7*recoil;A.hroll=-4+4*dip;
  A.hyaw=36+7*brake;A.blink=.52f*dip;stretch=-.059f*dip+.045f*recoil;
 }else if(name=="drowse"){
  // Blink, nod and tuck the bill under a wing. Only the breathing loops.
  float nod=beat(-.22f,.27f,.79f),tuck=sm(.16f,1.16f,u);
  A.y=1.035f-.068f*nod-.238f*tuck;A.fold=.82f*tuck;
  A.blink=min(1.f,.25f+.55f*nod+.80f*tuck);A.frown=.17f*(1-tuck);
  A.hpitch=8+15*nod+20*tuck;A.hyaw=36-54*tuck;A.yaw=36-7*tuck;
  A.hroll=-4-13*tuck;A.pitch=4-7*tuck;stretch=-.107f*tuck;
  wingCover=.82f*tuck;
 }else if(name=="nuzzle"){
  // Familiar birds stay an extra beat after the heart hop, leaning one
  // cheek into a gentle touch. Both feet stay on the same surface.
  float lean=beat(-.16f,.42f,1.03f),soft=sm(.0f,.29f,u)*(1-sm(.63f,1.f,u));
  A.y=1.042f-.08f*lean;A.yaw=20+16*u;A.hyaw=20+27*lean+16*u;
  A.hpitch=-7-15*soft;A.hroll=-4-24*lean;A.fold=.37f*lean;
  A.blink=soft;A.frown=.07f;A.open=.045f+.08f*lean;
  stretch=-.067f*lean;reach=.15f*lean;
 }else if(name=="walk"){
  stride=1;stridePhase=a;A.y=1.071f+.084f*h*h;A.hroll=5*h;
  A.pitch=11-5*h*h;A.hyaw=53+3*h;A.yaw=55;A.open=.10f+.14f*h*h;A.hpitch=-5+4*c*c;stretch=-.056f*h*h;reach=.08f*c*c;
 }else if(name=="fly"||name=="hover"||name=="fly_fish"){
  bool still=name=="hover";A.stomp=1;A.y=1.29f-.115f*c;
  A.pitch=still?17:46;A.yaw=still?42:65;A.open=.98f;A.hyaw=still?43:68;
  A.hpitch=(still?30:-6)+3*c;A.hroll=-2+3*h;A.frown=still?.83f:.33f;
  wingFlap=1.49f*c+.04f;
  if(name=="fly_fish"){
   // Come up wet, bank, brake, open the toes and fold both wings before the cut.
   float emerge=1-sm(0,.27,u),brake=sm(.57,.985,u),land=sm(.69,.92,u);
   A.y=1.26f+.12f*sinf(4.2f*a)-.22f*land-.095f*beat(.83,.92,1);
   A.pitch=33-30*emerge-29*brake;A.hpitch=2-17*emerge-4*brake+4*h;
   A.hyaw=65-11*brake;A.yaw=63-27*brake;A.hroll=-3+7*h;
   A.open=.98f-.93f*brake;A.sweep=.25f*beat(.49,.68,.86);
   A.stomp=1-land;A.mouth=.218f;A.frown=.95f-.28f*land;
   A.wet=1-sm(.02,.79,u);A.blink=beat(.83,.9,.97);
   wingFlap=1.22f*cosf(a*2.4f-.3f)+.24f;
   airborneBlend=1-sm(.65,.94,u);
  }
 }else if(name=="dive"){
  float tuck=sm(0,.78f,u);
  A.stomp=1;A.y=1.3f+.42f*tuck;A.pitch=21+49*tuck;A.yaw=44+20*tuck;A.hyaw=44+22*tuck;
  A.hpitch=30+22*tuck;A.open=.96f-.91f*tuck;A.sweep=.48f*curve-.11f*tuck;
  A.frown=.82f+.18f*tuck;A.mouth=.23f*sm(.66,.88,u);A.blink=sm(.69,.91,u);
 }else if(name=="eat"){
  float toss=beat(.12,.52,.83),gulp=beat(.57,.72,.91);
  A.hpitch=-2-47*toss+18*gulp;A.hyaw=54-18*sm(.68,.98,u);A.frown=.72f-.56f*toss;
  A.blink=beat(.48,.61,.8);A.mouth=.24f*(1-sm(.55,.66,u))+.30f*beat(.25,.49,.66);
  stretch=.088f*toss-.076f*gulp;reach=.066f*gulp;A.fold=.42f*gulp;
  A.open=.04f+.125f*beat(.49,.61,.77);A.hroll=-3+6*gulp;
 }else if(name=="happy"){
  legHop=.23f*max(0.f,1-sq(2*u-1));A.y+=legHop;A.blink=sm(.04,.16,u)*sm(.98,.84,u);
  A.open=.055f+.48f*p;A.sweep=.47f*p;A.hyaw=18;A.yaw=20;A.frown=0;A.hroll=9*h;
  A.mouth=.31f*p;A.hpitch=-7-15*p;
 }else if(name=="sing"){
  float note=beat(.03,.25,.52)+beat(.46,.69,.94);
  A.mouth=.57f*note;A.hyaw=44;A.hpitch=-9-23*note;A.frown=.08f;
  A.blink=sm(.73,.93,note);A.open=.09f+.23f*note;stretch=.099f*note;
 }else if(name=="watch"){
  A.hyaw=33+31*h;A.hpitch=-10+17*c;A.hroll=13*h;A.frown=.14f;stretch=.10f;
  A.blink=beat(.65,.70,.75);
 }else if(name=="sleep"||name=="dead"){
  A.y=.797f+.03f*h;A.fold=.82f;A.blink=1;A.frown=0;A.hpitch=28+3*h;
  A.hyaw=-18;A.yaw=29;A.hroll=-17;A.pitch=-3;stretch=-.107f;wingCover=.82f;
  if(name=="dead"){A.y=.766f;A.hpitch=-3;A.hyaw=27;A.pitch=83;A.hroll=-48;A.stomp=1;A.open=.08f;A.wet=.7f;A.mouth=.15f;dazed=true;}
 }else if(name=="sun"){
  A.blink=1;A.hpitch=-27-7*p;A.frown=0;A.mouth=.057f*p;A.open=.04f+.31f*p;
  A.hroll=9*h;A.yaw=32;A.hyaw=38;
 }else if(name=="poop"){
  A.y-=.083f*p;A.fold=p*.86f;A.pitch=14+23*p;A.hpitch=-11+16*p;
  A.frown=1;A.blink=sm(.42,.78,p);A.open=.13f+.28f*p;A.yaw=62;A.hyaw=58;
 }else if(name=="peck"){
  float jab=1-sm(.02,.61,u)+sm(.75,1,u);
  A.yaw=68; A.pitch=5+15*jab;A.hyaw=72;A.hpitch=3-6*jab;A.frown=1;
  reach=.186f*jab;A.y=.955f;stretch=-.089f*jab;
 }else if(name=="hide"){
  A.y=.89f-.039f*p;A.fold=.83f;A.blink=1-sm(.72,.86,p);A.frown=.21f;
  A.hpitch=12;A.hyaw=9+18*p;A.yaw=16;A.hroll=-11;stretch=-.074f;
  wingCover=.89f-.31f*p;A.open=.43f;
 }else if(name=="shake"){
  float flick=beat(.02,.32,.79),turn=sinf(3.45f*a)*flick;
  A.wet=1-sm(0,.69,u);A.yaw=24-7*turn;A.hyaw=24+44*turn;A.hroll=27*cosf(a*3.45f)*flick;
  A.open=.05f+.61f*flick;A.sweep=turn*.35f;A.frown=.17f;A.blink=sm(.01,.14,u)*(1-sm(.63,.79,u));
  A.hpitch=7-19*beat(.54,.77,1);A.y-=.095f*flick;
 }else if(name=="puff"){
  // Flinch, spring open, then give the viewer a suspicious sideways look.
  float flinch=beat(0,.105,.225),pop=beat(.10,.29,.82),look=sm(.51,.84,u);
  float up=max(0.f,1-sq((u-.331f)/.183f));
  legHop=.246f*up;A.y=1.025f-.146f*flinch+legHop-.067f*beat(.47,.54,.71);
  A.fold=.9f*flinch;A.stomp=.20f*up;A.blink=flinch+.93f*beat(.5,.565,.623);
  A.frown=.72f-.7f*up+.26f*look;A.hpitch=-3-22*pop+9*flinch;
  A.hyaw=29-26*pop+5*look;A.yaw=21;A.mouth=.42f*up;
  plume=.012f+.172f*pop;stretch=.243f*pop-.11f*flinch;reach=.065f*pop;
  A.open=.088f+.686f*pop;A.sweep=.255f*pop;A.hroll=-3+12*look-7*pop;
 }else if(name=="shiver"){
  offset=h*.038f;A.hroll=8*h;A.hyaw=24+4*h;A.yaw=28;
  A.hpitch=7+4*c;A.frown=.41f;A.fold=.56f;A.y-=.055f;plume=.058f;
 }else if(name=="forage"){
  float jab=beat(.068,.30,.455),toss=beat(.49,.665,.886),gulp=beat(.715,.827,.945);
  A.pitch=10+32*jab;A.hyaw=56-19*sm(.78,1,u);A.hpitch=-6+39*jab-34*toss+17*gulp;
  A.blink=beat(.20,.29,.37)+beat(.664,.72,.80);A.y=1.03f-.104f*jab;
  A.mouth=.17f*sm(.255,.335,u)*(1-sm(.682,.785,u))+.107f*toss;
  A.frown=.84f-.67f*sm(.337,.49,u);A.hroll=-5-11*beat(.35,.465,.555);
  stretch=.068f*toss-.06f*gulp;reach=.088f*jab;A.fold=.35f*gulp;
 }
 A.center={offset,A.y,0};A.body=R().ry(A.yaw*rd).rx(A.pitch*rd);
 A.face=R().ry(A.hyaw*rd).rx(A.hpitch*rd).rz(A.hroll*rd);
 A.head=A.center+A.body*V{0,.591f-.076f*A.fold,.195f+reach}+Y*stretch;
 A.head.y=max(.795f,A.head.y);
 bird();
 if(name=="fly_fish" || (name=="eat"&&u<.64f)){
  float gulp=name=="eat"?sm(.31,.64,u):0;
  V origin=beaktip-A.face.c*(.19f+1.07f*gulp)-A.face.b*(.093f+.064f*gulp);
  drawFish(origin,R().rz(1.11f+.18f*h-.42f*gulp).ry(.26f+.76f*gulp),sin(2*a));
 }
 if(name=="happy"){
  valentine({.885f+.042f*h,2.21f+.48f*u,.35f},.18f*curve,-.24f);
  valentine({-.80f-.27f*u,2.13f+.47f*u,.39f},.13f*curve,.32f);
 }
 if(name=="forage"&&u>=.32f&&u<.775f)worm(a,sm(.59,.775,u));
 if(name=="shake"){
  RNG g{8045};
  for(int j=0;j<27;j++){
   float age=u-.42f*g.f(),vel=2.13f+1.53f*g.f(),dy=1+4*g.f(),rad=.019f+.026f*g.f();
   if(age>0&&age<.38f)drop(A.head+V{(j%2?1.f:-1.f)*(.45f+age*vel),age*(dy-10*age),.45f},rad*sm(.38f,.18f,age),1.13f);
  }
 }
}
// ./film sprite action index count size aa furScale output
int sprite(int argc,char** argv){
 if(argc!=9)return 2;
 string name=argv[2];int frame=atoi(argv[3]),count=atoi(argv[4]),size=atoi(argv[5]);
 AA=atoi(argv[6]);hairScale=atof(argv[7]);W=H=size*AA;
 bool visiting=name.rfind("visitor_",0)==0;
 if(visiting)name=name.substr(8);
 bool once=name=="fly_fish"||name=="eat"||name=="dive"||name=="shake"||name=="forage"||name=="puff"
   ||name=="push"||name=="settle"||name=="drowse"||name=="nuzzle";
 float u=float(frame)/(once?count-1:count);
 bool miss=name=="miss",icon=name=="icon";
 timeS=miss?frame/15.f:0;
 img.assign(W*H,Pixel{{182,210,215},-100.f});
 angle=miss?.242f:.155f;
 eye={0,sinf(angle),cosf(angle)};up={0,eye.z,-eye.y};halfv=(eye+L).unit();
 float width=3.86f;viewx=.100f;
 if(name=="fly"||name=="fly_fish"||name=="hover"||name=="dive"){width=4.68f;viewx=.203f;}
 if(name=="peck"){width=4.30f;viewx=.047f;}
 if(name=="forage"){width=4.17f;viewx=.253f;}
 if(name=="eat"){width=4.24f;viewx=.184f;}
 if(name=="egg"){width=4.64f;viewx=0;}
 if(name=="hide"||name=="puff"||name=="shake"||name=="sleep")viewx=0;
 if(name=="happy"||name=="shake"){width=4.41f;viewx=.03f;}
 if(name=="push"){width=mix(3.86f,4.68f,sm(.14f,1,u));viewx=mix(.1f,.203f,u);}
 if(name=="settle"){width=3.86f+.31f*(1-u);viewx=.1f+.02f*(1-u);}
 if(name=="drowse")viewx=.1f*(1-u);
 if(name=="nuzzle"){width=mix(4.41f,3.86f,u);viewx=mix(.03f,.10f,u);}
 if(name=="puff"){width=4.77f;viewx=.096f;}
 scale=W/width;viewy=.3375f*width-.121f;
 if(icon){scale=W/2.99f;viewx=.043f;viewy=1.14f;}
 float pool=1;
 if(miss){
  A.init();
  pool=S(.0,.32)*sm(6.58f,6.09f,timeS);
  float spread=S(1.86,2.6)*sm(4.20f,3.49f,timeS);
  width=mix(3.86f,5.84f+.21f*spread,pool);
  viewx=mix(A.x+.146f,-.072f+.91f*S(1.56,2.50)+.19f*S(2.62,3.11)-.52f*S(3.41,4.35),pool);
  viewy=.3375f*width-mix(.178f,.555f,pool);scale=W/width;
  floorPlane();bird();contactShadows();if(frame>=3)fish();water();
 }else if(name=="egg")eggPose(u);else actor(name,u);
 vector<unsigned char> bytes;bytes.reserve(size*size*4);
 for(int y=0;y<H;y+=AA)for(int x=W-AA;x>=0;x-=AA){
  V acc{};float coverage=0;
  for(int j=0;j<AA;j++)for(int i=0;i<AA;i++){
   int xx=x+i,yy=y+j;auto v=img[yy*W+xx];
   if(v.z< -99)continue;
   float alpha=1;
   if(miss){
    float z=((yy-H*.5f)/scale-viewy)/eye.y;
    if(v.z<=z*eye.z+.0001f){
     if(z<-.85f||z>2.7f||pool==0)continue;
     float edge=pondEdge((xx-W*.5f)/scale+viewx,z);
     alpha=pool*sm(.012f,.115f,min(xx,W-xx)/float(W))*sm(.018f,-.006f,edge)*(.83f+.17f*sm(-.09f,-.03f,edge));
    }
   }
   if(visiting){
    float blue=sm(4,52,v.c.z-v.c.x);
    v.c=mix(v.c,V{v.c.x*.81f,v.c.y*1.28f,v.c.z*.81f},blue);
   }
   acc=acc+v.c*alpha;coverage+=alpha;
  }
  if(coverage<=0){bytes.insert(bytes.end(),4,0);continue;}
  for(float v:{acc.x,acc.y,acc.z})bytes.push_back((unsigned char)clamp(v/coverage+.5f,0.f,255.f));
  bytes.push_back((unsigned char)clamp(255*coverage/(AA*AA)+.5f,0.f,255.f));
 }
 png_image out{};out.version=PNG_IMAGE_VERSION;out.width=out.height=size;out.format=PNG_FORMAT_RGBA;
 return png_image_write_to_file(&out,argv[8],0,bytes.data(),0,NULL)?0:1;
}

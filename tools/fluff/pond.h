// World y=0 is the waterline. The fish and its wake share a trajectory.
float fishX(){return 1.13f-.36f*S(.28,.65)-.122f*S(1.23,1.72)+1.14f*S(2.01,2.55)+1.10f*S(2.47,3.14)+.063f*S(3.19,3.65);}
float fishZ(){return .49f+.28f*S(.3,.65)-.21f*S(1.28,1.68)+.38f*S(2.06,2.58)-.19f*S(2.65,3.25)+.048f*sinf(timeS*8);}
float fishY(){return min(-.012f, -.107f+.018f*sinf(10*timeS)+.093f*hump(.27,.58)+.083f*hump(1.27,1.64)+.052f*hump(2.19,2.48)+(.073f+.015f*sinf(34*timeS))*hump(2.40,3.26)-.27f*S(3.15,3.64));}
float finBeat(){return sinf(timeS*25)+.36f*sinf(timeS*44);}
void drawFish(V p,R m,float flap){
 auto tint=[](float v,float h){return mix(V{249,232,201},mix(V{166,205,208},V{24,92,138},sm(.02f,.93f,h)),sm(-.62f,.17f,h));};
 solid(p,{.272f,.110f,.088f},m,[&](V q,V n,V d){
 float a=sinf(51*d.x+1.5f*sinf(d.y*12)),b=cosf(d.y*15);
 float layer=(.60f+.40f*a)*(.55f+.45f*b)*sm(.55f,.26f,d.x);
 V c=tint(d.x,d.y)*(1.f-.21f*layer)+V{41,43,46}*sm(.61f,1.f,layer);
 c=mix(c,V{44,113,135},.43f*sm(.06f,.0f,abs(d.x+.09f+.035f*d.y))*sm(.62f,.22f,d.x));
 c=mix(c,V{255,197,83},.85f*sm(.105f,.015f,abs(d.y-.098f+.025f*sinf(6*d.x)))*sm(.43f,.18f,d.x));
 return shade(q+Y*.63f,n,c,.67f,22);},38);
 for(int s:{1,-1}){
 V ep=p+m*V{.163f,.014f,s*.069f};
 ball(ep,{.041f,.04f,.016f},m,{245,219,164},.27f);ball(ep+m.c*(s*.014f),{.028f,.030f,.011f},m,{14,29,35},.88f);
 R q=m.rz(.62f*s+.17f*flap).ry(.44f*flap);
 V tail=p-m.a*.232f;
 for(int j=0;j<6;j++){
 R h=m.rz(s*(.06f+j*.107f)+.39f*flap).ry(.65f*flap);
 float r=.081f+j*.0065f;ball(tail-h.a*r,{r,.014f,.009f},h,mix(V{30,126,157},V{254,158,75},float(j)/6),.21f,9);}
 ball(p+m*V{-.011f,-.034f,.066f*s},{.063f,.018f,.012f},m.rz(.42f+.18f*flap),{220,176,124},.25f);
 line(p+m*V{.224f,-.031f,.045f*s},p+m*V{.269f,-.022f,.008f*s},{68,69,70},.008f);
 }
 ball(p+m*V{-.048f,.106f,0},{.070f,.027f,.012f},m.rz(-.3f),{112,165,182},.24f);
}
float edgeWave(float d,float w){return expf(-sq(d/w));}
float pondEdge(float x,float z){
 float surge=S(2.2,2.82)*(1-S(3.58,4.45));
 float r=sqrtf(oval(x-.90f-.46f*surge,z-.79f,1.58f+.61f*surge,1.37f));
 return r-1+.037f*sinf(6*x+2*z)+.027f*cosf(4*z-3*x)+.014f*sinf(14*x+z*6.2f)+.008f*cosf(18*z+x*12);
}
V pond(float x,float z,V c){
 if(z< -2.7f||z>3.3f)return c;
 float dt=timeS-2.51f,edge=pondEdge(x,z);
 float depth=sm(.009f,-.008f,edge);
 float dr=sqrtf(sq(x-1.12f)+sq(z-1.18f));
 float u=sinf(x*9+3*z+timeS*1.4f)*sinf(12*z-1.13f*timeS+2*x);
 float caust=sin(22*z+x*9+u+sinf(.32f*x)*2)+sinf(13*x+13*z+.87f*timeS+u);
 V water=mix(c,V{46,184,187},.54f+.041f*u+.021f*caust+.015f*z);
 water=water+V{34,31,30}*pow4(.5f*caust);
 auto ring=[&](float dist,float age,float maxlife,float vel){
 if(age<=0||age>maxlife)return 0.f;
 float off=dist-age*vel;
 return (edgeWave(off,.045f)-.82f*edgeWave(off+.053f,.061f)+.56f*edgeWave(off+.171f,.049f))*(1-sm(.11,maxlife,age));};
 float spray=ring(dr,dt,.97f,2.3f)+ring(dr,dt-.17f,.95f,1.9f)+ring(hypotf(x-.35f,z-.67f),dt-.9f,.83f,2.1f);
 float fl=ring(hypotf(x-1.32f,z-.54f),timeS-.31f,.67f,1.63f)+ring(hypotf(x-1.07f,z-.71f),timeS-1.36f,.69f,1.74f)+ring(hypotf(x-2.77f,z-.76f),timeS-3.11f,.85f,1.88f)+ring(hypotf(x-2.05f,z-.87f),timeS-2.78f,.50f,1.67f);
 float wr=hypotf((x-fishX())*.74f,z-fishZ());
 float wake=(1-S(3.21,3.56))*sm(.14f,.0f,fishY())*sm(1.0f,.28f,wr);
 water=water+V{53,44,38}*(wake*(edgeWave(wr-.29f-.04f*finBeat(),.038f)+.47f*edgeWave(wr-.45f,.028f)));
 water=water+V{79,64,47}*edgeWave(edge+.081f,.016f)*(.5f+.5f*sinf(12*x+z*7));
 float impactDrop=ring(hypotf(x-0.944f,z-1.963f),timeS-5.79f,.75f,1.7f);
 water=water+V{80,65,54}*(spray+.83f*fl+impactDrop)+V{49,34,21}*edgeWave(edge+.027f,.027f);
 V out=mix(c,water,depth)-V{55,47,37}*edgeWave(edge,.012f);
 float fishShade=expf(-oval(x-fishX(),z-fishZ()-.24f,.315f,.168f))*sat(1-fishY()*1.2f);
 out=out-V{44,39,37}*(fishShade*(1-S(3.09,3.52)));
 return out;
}
// Save the small region behind the fish so we can composite submerged
// geometry through a moving surface without erasing the bird in front.
void fish(){
 if(timeS>3.65)return;
 float turn=S(1.75,2.11),t=timeS,flap=finBeat();
 float angle=5*sinf(t*15)+22*pulse(.29,.38,.46)-16*pulse(.42,.52,.62)+19*pulse(1.28,1.39,1.50)-20*pulse(1.49,1.58,1.68)+14*pulse(2.36,2.51,2.81)-22*pulse(2.81,3.11,3.37)+10*flap*S(2.34,2.72);
 V p{fishX(),fishY(),fishZ()},q=screen(p);
 R m=R().ry(pi*(1-turn)+.13f*flap).rz(angle*rd).rx(.14f*flap);
 int x0=max(0,int(q.x-.55f*scale)),x1=min(W,int(q.x+.55f*scale+1)),y0=max(0,int(q.y-.55f*scale)),y1=min(H,int(q.y+.55f*scale+1));
 if(x1<=x0||y1<=y0)return;
 vector<Pixel> bg;
 for(int y=y0;y<y1;y++)for(int x=x0;x<x1;x++){
  auto &v=img[y*W+x]; bg.push_back(v);
  float z=((y-H*.5f)/scale-viewy)/eye.y;
  if(v.z<=z*eye.z+.0001f)v.z=-100;
 }
 drawFish(p,m,flap);
 int i=0;
 for(int y=y0;y<y1;y++)for(int x=x0;x<x1;x++){
  auto &v=img[y*W+x];Pixel base=bg[i++];
  if(v.z< -99 || v.z==base.z){v=base;continue;}
  float u=(x+.5f-W*.5f)/scale+viewx,proj=viewy+(H*.5f-y-.5f)/scale;
  float h=proj*eye.z+v.z*eye.y,depth=-proj/eye.y;
  float level=.009f*sinf(21*u+11*t)+.006f*sinf(36*u-18*t);
  float under=sm(.009f,-.016f,h-level);
  if(under>0){
   float f=sm(.0f,-.08f,pondEdge(u,depth))*sm(.36f,.13f,-h);
   V dipped=mix(v.c,V{9,123,149},.37f);
   dipped=mix(dipped,base.c,.12f+.82f*sm(.093f,.216f,-h));
   float foam=edgeWave(h-level+.012f,.011f)+.38f*edgeWave(h-level+.054f,.007f);
   float shimmer=proj+.010f*sinf(17*u+8*t)+.017f*sinf(u*6+2*t);
   float shine=edgeWave(shimmer+.281f,.005f)+.57f*edgeWave(shimmer+.331f,.007f);
   float front=depth-fishZ()-.40f+.044f*sinf((u-fishX())*12+6*t)+.03f*flap;
   dipped=mix(dipped,base.c,.69f*sm(.045f,.14f,front));
   shine+=.94f*edgeWave(front-.098f,.028f);
   dipped=dipped+V{134,125,109}*(foam+.46f*shine);
   v.c=mix(v.c,mix(base.c,dipped,f),under);
   if(h<=0)v.z=base.z;
  }
 }
}
void contactShadows(){
 for(int y=H*.48f;y<H;y++){
 float z=((y-H*.5f)/scale-viewy)/eye.y;if(abs(z)>3.4)continue;
 for(int x=0;x<W;x++){
 Pixel &a=img[y*W+x];float u=(x-W*.5f)/scale+viewx;
 if(a.z>z*eye.z+.012f)continue;
 float shade=.36f*expf(-oval(u-A.x,z-A.center.z,.65f,.70f))*sm(1.14f,.90f,A.y);for(auto foot:feet){
 float e=oval(u-foot.x-.033f,z-foot.z-.05f,.169f,.164f);
 shade+=.64f*expf(-e)*sm(.33f,.06f,foot.y);
 }
 float ground=expf(-oval(u-A.head.x,z-A.head.z,.69f,.65f))*sm(1.21,.68,A.head.y);
 shade+=.46f*ground;
 a.c=pond(u,z,a.c)*(1-.67f*shade);
 }}
}
void drop(V p,float r,float stretch=1,float tilt=0,bool tear=false){
 if(r<.002f||p.y<-.01)return;
 V center=screen(p);float rad=scale*r;float co=cosf(tilt),si=sinf(tilt);
 int bound=ceilf(rad*(stretch+1));
 for(int y=max(0,int(center.y)-bound);y<=min(H-1,int(center.y)+bound);y++)
 for(int x=max(0,int(center.x)-bound);x<=min(W-1,int(center.x)+bound);x++){
 float dx=(x+.5f-center.x)/rad,dy=(center.y-y-.5f)/rad;
 float b=(-si*dx+co*dy)/stretch,a=(co*dx+si*dy);
 if(tear){float radius=1-.54f*sm(-.36f,1.f,b);a/=radius;}
 float e=sq(a)+sq(b);if(e>=1)continue;
 float f=sqrtf(1-e);V bg=img[y*W+x].c;
 float shine=(edgeWave(sqrtf(oval(a+.37f,b-.47f,.23f,.17f)),1)+.65f*edgeWave(sqrtf(oval(a-.24f,b+.6f,.41f,.24f)),1));
 V base=mix(bg,V{38,95,121},.46f) + V{112,99,90}*sq(sat(.4f-b));
 base=mix(base,V{235,251,251},.86f*edgeWave(e-.77f,.125f));
 base=mix(base,V{38,90,105},.7f*sm(.89f,1.f,e));
 base=base+white*shine;
 px(x,y,center.z+r*f,base,.94f);
 }}
void water(){
 float dt=timeS-2.5f;
 // Tail flicks and the final dive eject a few droplets from the true surface.
 for(int j=0;j<5;j++){
  float when[]={.31f,1.35f,2.38f,3.105f,2.785f},xs[]={1.34f,1.07f,1.36f,2.77f,2.05f},zs[]={.55f,.7f,.9f,.76f,.87f};
  RNG g{unsigned(467*j+1027)};
  for(int k=0;k<(j==3?34:14);k++){
   float age=timeS-when[j]-.063f*g.f(),a=g.f()*2*pi,speed=.65f+g.f()*1.69f,vy=(.84f+g.f()*2.13f)*(j==3?1.39f:1);
   float h=age*(vy-8.7f*age),r=.012f+.022f*g.f();
   if(age<0||h<=0)continue;
   drop({xs[j]+cosf(a)*age*speed,h,zs[j]+sinf(a)*age*speed},r,1.27f,atan2f(-speed*cosf(a),vy-17.4f*age));
  }
 }
 if(dt>0&&dt<1.65){
 if(dt<.38f){
 surface(156,14,[&](float u,float v){
 float a=2*pi*u;
 float q=(.65f+.24f*sinf(a*9)+.10f*sinf(a*13+.44f));
 float wave=.07f+.13f*pow4(q)+.08f*pow4(.5f+.49f*sinf(a*21));
 float fade=sm(0,.055,dt)*sm(.35,.11,dt);
 float r=.47f+dt*1.62f+.16f*v*v+.06f*q;
 V pp=V{1.014f,.016f+wave*fade*v,1.1f}+V{cosf(a),0,sinf(a)}*r;
 V col=mix(V{128,180,184},V{254,255,255},sm(.32,.55,v)*.47f+sm(.81,.94,v)*.53f)+V{42,31,29}*sinf(a*19+v*2.8f);
 return Vertex{pp,col};});
 }
 RNG rng{1468233};
 for(int i=0;i<106;i++){
 float age=dt-rng.f()*.12f,theta=rng.f()*2*pi,vy=1.3f+rng.f()*5.6f,k=1.39f+rng.f()*2.8f;
 float rad=.012f+.034f*rng.f();
 float y=vy*age-9.2f*age*age,dist=.42f+k*age;
 if(age<0||y<.005f)continue;
 V p={1.02f+cosf(theta)*dist,y,1.08f+sinf(theta)*dist};
 drop(p,rad,1+.135f*abs(vy-18.4f*age),atan2f(-k*cosf(theta),vy-18.4f*age));
 }
 for(int j=0;j<38;j++){
 float a=(j+.65f*rng.s())*2*pi/38,life=.155f+rng.f()*.18f,init=sm(.0f,.087f,dt),cut=sm(life,.12f,dt);
 if(dt>life)continue;
 V v{cosf(a),0,sinf(a)};
 float w=(.023f+rng.f()*.21f)*init*cut;
 for(int k=0;k<=16;k++){
 float u=k/16.f;
 V p=V{.99f,.025f,1.13f}+v*(.46f+1.64f*dt+.122f*u*u)+Y*(u*w);
 float rr=(.047f-.031f*u)*cut;
 if(k==16)drop(p,rr,1);
 if(k>0){
 float u0=(k-1)/16.f;V q=V{.99f,.025f,1.13f}+v*(.46f+1.64f*dt+.122f*u0*u0)+Y*(u0*w);
 V tint=mix(V{111,161,169},V{228,247,249},.52f+.38f*sinf(j*7.3f+u*5));
 strand(screen(q),screen(p),tint,tint,rr*scale*1.5f,.79f);
 V delta=X*(rr*.58f)+Z*.006f;
 strand(screen(q+delta),screen(p+delta),white,white,rr*.52f*scale,.88f);
 }
 }}
 }
 for(int s:{-1,1}){
 float a=timeS-(s>0?4.47f:4.21f);
 if(a<.23f&&timeS>3.81){
 V p=A.center+A.body*V{1.047f*s,-.719f,-.129f};
 p.y-=8.8f*sq(max(0.f,a));drop(p,.029f,1.8f,0,true);}
 }
 if(timeS>5.79f && timeS<6.01f){
 for(int k=-1;k<=1;k++){
 float d=timeS-5.79f;
 drop({.944f+k*.71f*d,.012f+(k==0?1.91f:1.24f)*d-9.3f*d*d,1.963f},.017f,1.1f);
 }}
 if(timeS>=3.64f&&timeS<5.80f){
 float h=S(3.64,4.16),q=S(5.26,5.45),fall=max(0.f,timeS-5.46f);
 V p=beaktip+V{0,-.106f*h-.067f*q-9.3f*fall*fall,.036f};
 if(fall>0){p.x=0.944f;p.z=1.963f;p.y=1.211f-10.87f*fall*fall;}if(fall<.045f)for(int j=0;j<9;j++){float k=j/9.f;drop(mix(beaktip+Z*.032f,p,k),(.010f+.010f*k)*h*(1-sm(0,.045,fall)),1.23f);}
 drop(p,.056f*h,(1.46f+.45f*q)*(1-.38f*sm(0,.086f,fall)),0,true);
 }
}

#include <algorithm>
#include <vector>
#include <cmath>
#include <cstdio>
#include <cstdint>
#include <string>
#include <png.h>
using namespace std;
constexpr float pi=3.141592654f,rd=pi/180;
struct V{
 float x=0,y=0,z=0;
 V operator+(V b)const{return{x+b.x,y+b.y,z+b.z};}
 V operator-(V b)const{return{x-b.x,y-b.y,z-b.z};}
 V operator*(float a)const{return{x*a,y*a,z*a};}
 V operator*(V b)const{return{x*b.x,y*b.y,z*b.z};}
 V operator/(V b)const{return{x/b.x,y/b.y,z/b.z};}
 V operator-()const{return{-x,-y,-z};}
 float dot(V b)const{return x*b.x+y*b.y+z*b.z;}
 V cross(V b)const{return{y*b.z-z*b.y,z*b.x-x*b.z,x*b.y-y*b.x};}
 float len()const{return sqrtf(dot(*this));} V unit()const{return *this*(1/(len()+1.e-10f));}
 V rx(float a)const{float c=cosf(a),s=sinf(a);return {x,c*y-s*z,s*y+c*z};}
 V ry(float a)const{float c=cosf(a),s=sinf(a);return {c*x+s*z,y,c*z-s*x};}
 V rz(float a)const{float c=cosf(a),s=sinf(a);return {c*x-s*y,s*x+c*y,z};}
};
const V X{1,0,0},Y{0,1,0},Z{0,0,1},white{255,255,255};
struct R{
 V a=X,b=Y,c=Z;
 V operator*(V p)const{return a*p.x+b*p.y+c*p.z;}
 V inv(V p)const{return{p.dot(a),p.dot(b),p.dot(c)};}
 R rx(float t)const{return{a,b*cosf(t)+c*sinf(t),c*cosf(t)-b*sinf(t)};}
 R ry(float t)const{return{a*cosf(t)-c*sinf(t),b,c*cosf(t)+a*sinf(t)};}
 R rz(float t)const{return{a*cosf(t)+b*sinf(t),b*cosf(t)-a*sinf(t),c};}
};
R orient(V dir,V up=Y){V c=dir.unit(),a=up.cross(c).unit();return {a,c.cross(a),c};}
float sat(float a){return max(0.f,min(1.f,a));}
float sq(float a){return a*a;}float pow4(float a){return sq(sq(a));}
float sm(float a,float b,float v){float f=sat((v-a)/(b-a));return sq(f)*(3-2*f);}
template<class T>T mix(T a,T b,float k){return a+(b-a)*k;}
unsigned hash32(unsigned a){a^=a>>16;a*=0x7feb352d;a^=a>>15;a*=0x846ca68b;a^=a>>16;return a;}
struct RNG{unsigned a;float f(){a^=a<<13;a^=a>>17;a^=a<<5;return a*(1.f/4294967296.f);}float s(){return f()*2-1;}V vec(){return {s(),s(),s()};}};
float hash1(int a){return (hash32(a)&65535)/65535.f;}
float timeS;int W,H,AA,QL;float scale,viewx,viewy,angle=.242f;
V eye,up,L=V{-.48,.82,.52}.unit(),halfv;
V screen(V p){return {(p.x-viewx)*scale+W*.5f,H*.5f-(p.dot(up)-viewy)*scale,p.dot(eye)};}
struct Pixel{V c;float z;};vector<Pixel> img;
void px(int x,int y,float z,V c,float a=1){
 if(unsigned(x)>=W||unsigned(y)>=H)return;
 auto &o=img[y*W+x];if(z>o.z){o.z=z;o.c=mix(o.c,c,a);}
}
void strand(V p,V q,V c,V d,float w,float a=1){
 V delta=q-p;float dxy=max(abs(delta.x),abs(delta.y));int n=min(250,1+int(dxy));
 float m=1.f/n;V dp=delta*m,dc=(d-c)*m;bool vertical=abs(delta.y)>abs(delta.x);
 for(int i=0;i<=n;i++,p=p+dp,c=c+dc){
 int x=int(p.x),y=int(p.y);px(x,y,p.z,c,a);
 if(w>1.01f){float r=w*.5f;for(int j=1;j<r+.52f;j++){float op=sat(r+.52f-j)*a;
 if(vertical){px(x-j,y,p.z,c,op);px(x+j,y,p.z,c,op);}else {px(x,y-j,p.z,c,op);px(x,y+j,p.z,c,op);}}}
 }
}
void line(V a,V b,V c,float w){strand(screen(a),screen(b),c,c,max(1.f,w*scale));}
void tri(V a,V b,V c,V ca,V cb,V cc){
 V v=b-a,w=c-a;float det=v.x*w.y-v.y*w.x;if(abs(det)<1e-6f)return;float id=1/det;
 int l=max(0,(int)min({a.x,b.x,c.x})),r=min(W-1,(int)max({a.x,b.x,c.x}));
 int h=max(0,(int)min({a.y,b.y,c.y})),k=min(H-1,(int)max({a.y,b.y,c.y}));
 V dv=cb-ca,dw=cc-ca;
 for(int y=h;y<=k;y++)for(int x=l;x<=r;x++){
 float dx=x+.5f-a.x,dy=y+.5f-a.y;float u=(dx*w.y-dy*w.x)*id;if(u<0||u>1)continue;float t=(dy*v.x-dx*v.y)*id;if(t<0||u+t>1)continue;
 px(x,y,a.z+v.z*u+w.z*t,ca+dv*u+dw*t);}
}
struct Vertex{V p,c;};
template<class F>void surface(int resU,int resV,F f){
 vector<Vertex> buf(resU+1);for(int j=0;j<=resV;j++){Vertex last{},next{};
 for(int i=0;i<=resU;i++){Vertex r=f(float(i)/resU,float(j)/resV);r.p=screen(r.p);if(j&&i){
 tri(last.p,next.p,r.p,last.c,next.c,r.c);
 tri(last.p,buf[i].p,r.p,last.c,buf[i].c,r.c);}
 last=buf[i];buf[i]=next=r;}}
}
V shade(V p,V n,V c,float gloss=0,float shine=28){
 float diff=n.dot(L),rim=1-sat(n.dot(eye)),bounce=sat(-n.y);
 float a=.792f+.22f*diff+.115f*sat(diff)+.08f*n.y+.15f*sq(rim);
 a*=.66f+.34f*sm(-.10f,.25f,p.y);
 return c*a+V{32,19,10}*(bounce*sat(2*p.y))+V{26,29,30}*pow4(rim)+white*(gloss*powf(sat(halfv.dot(n)),shine));}
template<class F>void solid(V pos,V size,R M,F f,int k=24){
 surface(k*2,k,[&](float u,float v){float h=(v-.5f)*pi,t=u*2*pi;V d{cosf(h)*sinf(t),sinf(h),cosf(h)*cosf(t)};
 V p=pos+M*(size*d),n=M*((d/size).unit());return Vertex{p,f(p,n,d)};});}
void ball(V pos,V size,R M,V c,float gloss=0,int k=16){solid(pos,size,M,[&](V p,V n,V d){return shade(p,n,c,gloss);},k);}
void tube(V a,V b,float r,float l,V col,float gloss=.1f){
 R r0=orient(b-a,abs((b-a).unit().y)>.95?X:Y);
 surface(18,5,[&](float u,float v){V n=r0*V{cosf(2*pi*u),sinf(2*pi*u),0};V p=mix(a,b,v)+n*mix(r,l,v);return Vertex{p,shade(p,n,col,gloss)};});}
float S(float a,float b){return sm(a,b,timeS);}
float pulse(float a,float b,float c){return S(a,b)*(1-S(b,c));}
float hump(float a,float b){float u=sat((timeS-a)/(b-a));return 4*u*(1-u);}
struct Anim{
 float x,y,yaw,pitch,hyaw,hpitch,hroll,blink,frown,mouth,lift,open,sweep,tip,wet,shock,land,stomp,fold;
 V center,head;R body,face;
 void init();
} A;
float noise(V d){return sinf(d.x*22+d.z*13+sinf(d.y*26))*sinf(d.y*26+d.x*12)+.45f*sinf(d.z*58+d.y*47+d.x*57);}
const V petrol{24,85,109},darkblue{19,53,78},azure{48,170,197},cream{255,235,211},orange{251,152,76},rust{212,92,39};
float oval(float x,float y,float dx,float dy){return sq(x/dx)+sq(y/dy);}
V headColor(V d){
 float side=abs(d.x),u=atan2f(side,d.z),y=d.y;float amp=noise(d);
 float m=y+.005f*amp;float gl=sinf(u*22+sinf(y*12)*.6f)*sinf(y*12+u*1.35f);
 V c=mix(petrol,darkblue,.22f+.24f*amp)+V{2,9,11}*gl;
 c=mix(c,azure,sm(.64f,.99f,gl)*sm(.12f,.32f,y)*.68f);
 float band=m-.095f*sinf(u*2-.2f);
 float under=sm(-.183f,-.315f,band)*sm(1.61f,1.17f,u);
 c=mix(c,mix(cream,orange,sm(-.68f,-1.1f,m)),under);
 c=mix(c,darkblue,sm(.197f,.036f,abs(band+.163f))*sm(1.9f,1.f,u)*.92f);
 // Paired azure flecks follow the natural fan of the crown.
 for(int i=0;i<3;i++){
  float t=.316f+.166f*i;float dx=(u-.23f*i)/.323f;
  float fleck=oval(.323f*(dx-roundf(dx))-.49f*(y-t),y-t-.028f*sinf(7*u),.042f,.083f);
  c=mix(c,V{57,180,208},.79f*sm(1.5f,.28f,fleck)*sm(1.82f,1.14f,u));
 }
 float patch=oval(u-.98f,band+.056f,.55,.16);
 c=mix(c,rust+V{11,12,2}*amp,sm(1.25f,.59f,patch));
 c=mix(c,V{14,61,83},sm(.145f,.042f,abs(band+.248f))*sm(.62,.96,u));float flash=oval(u-1.269f,band+.160f-.19f*(u-1.4f),.349f,.149);
 c=mix(c,cream,sm(1.4f,.65f,flash));
 float e=oval(u-.506f,m+.024f,.18f,.155f);
 c=mix(c,V{164,100,59},.86f*sm(2.f,.45f,e)*(1-.8f*A.blink));c=mix(c,V{40,30,32},sm(1.28f,.56f,e)*(1-.98f*A.blink));
 return c;
}
V bodyColor(V d){
 float h=d.z+.035f*noise(d)-.10f;
 V c=mix(darkblue,petrol,.54f+d.y*.27f);
 V belly=mix(orange,rust,.11f+.105f*noise(d)-.15f*d.y);
 belly=mix(belly,cream,sm(.22f,.46f,d.y-d.x*d.x*.36f));
 return mix(c,belly,sm(-.29f,.10f,h));}
V feet[2];float hairScale=1.f;
void fur(V pos,V size,R M,int count,int id,float len,int type,V col={},V comb={0,-1,0}){
 RNG rand{unsigned(id*184821+375)};float wet=A.wet;int num=int(count*hairScale);
 auto color=[&](V d){return type==1?headColor(d):type==2?bodyColor(d):col;};
 solid(pos,size,M,[&](V p,V n,V d){return shade(p,n,color(d))*.74f;},45);
 for(int i=0;i<num;i++){
 float y=rand.s(),t=rand.f()*pi*2,h=sqrtf(1-y*y);
 V d{h*cosf(t),y,h*sinf(t)},p=pos+M*(size*d),local=(d/size).unit(),n=M*local;
 RNG g{hash32(i+id*1000003u)+1};
 if(n.dot(eye)<-.48f)continue;
 float pitchNoise=noise(d);
 // Soft clumps and longer down at the cheeks and breast.
 float fluff = type==1 ? sm(.77f,.14f,abs(y+.27f))*sm(.22f,.63f,abs(d.x)) :
               type==2 ? sm(.09f,.71f,d.z) : 0.f;
 float direction= d.x>=0?1.f:-1.f;
 V flow=comb;
 if(type==1){flow=V{.48f*d.x,.33f-1.15f*sat(.78f-y),-.84f} ;
 if(y<-.2f)flow.y-=.75f;
 }else if(type==2)flow=V{.12f*d.x,-1,-.16f};
 float r=g.f();float k=len*(.53f+1.15f*g.f())*(1+.51f*fluff);float stray=(r>.935f?1.f:0);
 if(type==2)k*=.53f+.47f*sm(-.98f,-.67f,d.y);
 float eyeClear=1;
 if(type==1&&d.z>.55f){
 float e=oval(abs(d.x)-.48f,d.y+.025f,.253,.28);
 eyeClear=.17f+.83f*sm(.40,1.3,e);k*=eyeClear*(.35f+.65f*sm(.91,.6,d.z));
 }
 V across=local.cross(flow).unit();
 float mass=sin(28*d.x+37*d.z+17*d.y+2*noise(d));
 V f=(flow-local*flow.dot(local)+across*(.18f*pitchNoise+.19f*g.s()+.15f*sinf(10*d.z+14*d.x))).unit();
 V tang=M*f;V bend=M*across;float curl=.095f+.20f*g.f()+.18f*stray;
 float height=(.15f+.29f*g.f()+stray*.55f);
 if(type==1&&y>.16f){float spikes=sat(.5f+.55f*sinf(17*d.x+16*d.z+.7f*noise(d)))*wet;
 height+=spikes*spikes*.32f;k*=1+spikes*.21f;tang=tang+bend*spikes*.42f;}
 float alpha=.83f-.23f*stray;
 V jitter=g.vec();float wave=g.s(),cs=g.s();
 float wetfactor=wet*(type==1?sm(-.36,.32,y):.52f);
 V end=p+(n*height+tang*(1-.3f*wetfactor)+jitter*(.18f+.18f*stray)+bend*(wetfactor*mass*.32f))*k;
 end.y=max(.012f,end.y);
 float brightness=1+.136f*g.s()+.062f*pitchNoise+.045f*mass;
 V c=shade(p,n,color(d))*brightness;
 if(type==2) {
  V dist=p-A.head;float h=dist.len();
  c=c*(.77f+.23f*sm(.764f,.99f,h));
  for(V toe:feet){float len=(p-toe).len();c=c*(.60f+.40f*sm(.03f,.30f,len));}
 }
 if(type==2){float ao=sm(.08f,.60f,d.y)*sm(.10f,.55f,d.z);c=c*(1-.29f*ao);}
 if(type==1&&d.z>.82f&&d.y<.05f)c=c*(.63f+.37f*sm(.01f,.34f,abs(d.x)-d.y*.35f));
 c=c*(1-.18f*wetfactor)+V{29,34,38}*(.08f+.47f*stray+.29f*g.s());
 float shine=g.f(); if(shine>.90)c=c+V{37,39,39}*((shine-.90f)*10);
 V sp=screen(p),ep=screen(end);float thickness=(1.1f+.70f*g.f())*scale/420;
 V control=(bend*wave+n*.57f)*k*curl;
 V middle1=screen(mix(p,end,.36f)+control+n*(k*.092f));
 V middle2=screen(mix(p,end,.72f)-control*.20f+bend*(cs*k*curl*.42f)+n*(k*.112f));
 V root=c*.70f,mid=c*.94f,tip=c*1.035f+V{6,5,4};
 V j1=screen(mix(p,end,.185f)+control*.38f+n*(k*.073f)+bend*(k*.066f*cs));
 strand(sp,j1,root,root,thickness,alpha);
 strand(j1,middle1,root,mid,thickness*.9f,alpha);
 V j2=screen(mix(p,end,.528f)+control*.46f+n*(k*.122f)+bend*(k*.054f*wave));
 strand(middle1,j2,mid,mid,thickness*.85f,alpha);
 strand(j2,middle2,mid,tip,thickness*.76f,alpha);
 V j3=screen(mix(p,end,.86f)-control*.24f+n*(k*.07f)+bend*(k*(.085f*cs-.072f*wave)));
 strand(middle2,j3,tip,tip,thickness*.53f,alpha*.9f);
 strand(j3,ep,tip,c+V{12,11,9},thickness*.36f,alpha*.66f);
 }
}
constexpr float impact=2.55f,launch=1.86f;
void Anim::init(){
 float step=pulse(.64,1.06,1.35),crouch=pulse(1.39,1.735,1.91),jump=hump(launch,impact);
 float dive=S(2.0,2.53),sit=S(3.30,3.94),crash=S(2.45,2.548)*(1-sit),bounce=pulse(3.76,3.96,4.13);
 shock=sit;land=crash;wet=S(2.51,2.65);
 float breathe=.022f*sinf(5.3f*timeS)*(1-step)*(1-crash);
 x=-1.34f+.32f*S(.75,1.38f)-.085f*crouch+1.29f*sat((timeS-1.795f)/.82f)+.212f*S(2.48,2.83)-.39f*sit-.07f*bounce;
 y=.994f+breathe+.066f*step-.14f*crouch+1.023f*jump-.075f*crash-.126f*sit+.105f*bounce;
 yaw=53-6*step+6*dive-48*sit;
 pitch=6+18*S(.28,.65)+9*step+7*crouch-10*pulse(1.75,1.96,2.22)+49*S(2.05,2.59)+10*pulse(2.54,2.76,3.04)-80*sit-9*bounce;
 hyaw=53-11*S(.31,.57)+2*step+7*dive+10*pulse(3.17,3.46,3.77)-15*sit-14*S(4.19,4.41)+10*S(4.93,5.27)-21*S(5.82,6.21);
 hpitch=-16+46*S(.32,.60)-4*step-6*crouch+16*S(2.07,2.48)-24.0f*crash-48*sit-8*bounce+6*S(4.2,4.44)+7*pulse(5.65,5.87,6.14)-8*S(5.87,6.18);
 hroll=-4-10*pulse(.05,.30,.64)+3*step-4*crash+5*sit+12*S(4.21,4.48)-15*S(4.98,5.27)-8*S(5.9,6.2);
 blink=max({pulse(.233,.29,.35),pulse(1.22,1.283,1.35),S(2.41,2.52)*(1-S(3.085,3.27)),pulse(3.37,3.47,3.78),pulse(4.687,4.767,4.86),pulse(5.778,5.86,5.94)});
 frown=.78f+.22f*S(.36,.71)-.28f*jump-.81f*S(2.36,2.56)-.19f*sit;
 mouth=.1f*pulse(.19,.27,.38)+.27f*pulse(2.16,2.41,2.55)+.13f*sit+.16f*bounce+.07f*pulse(4.17,4.43,4.8)-.113f*S(5.78,5.88);
 lift=step;fold=crouch;stomp=S(1.83,2.06)*(1-S(3.47,3.84));
 open=.045f+.46f*step+.26f*crouch+.93f*pulse(1.73,1.955,2.13)+.85f*S(2.10,2.30)-.28f*S(2.70,3.02)-.53f*sit+.12f*bounce;
 sweep=.2f*step+.74f*pulse(1.83,1.95,2.08)-.46f*pulse(1.98,2.11,2.25)+.48f*S(2.09,2.35)-.65f*S(2.66,3.22)+.21f*sit;
 center={x,y,-.20f+.58f*S(1.78,2.77)};
 body=R().ry(yaw*rd).rx(pitch*rd);
 face=R().ry(hyaw*rd).rx(hpitch*rd).rz(hroll*rd);
 head=center+body*V{0,.591f-.076f*fold,.195f+.08f*step}+Y*(.035f*sinf(5*timeS)*(1-crash)-.085f*land+.096f*sit);
 head.y=max(.795f-.031f*crash,head.y);head=head+body.a*(.042f*sinf(timeS*4));
}
const V heads{.866f,.766f,.806f};
bool dazed=false;
void eyeball(int s){
 V dir=V{.482f*s,-.017f,.876f}.unit(),normal=A.face*dir;
 V base=A.head+A.face*(heads*dir);
 R m=orient(normal,A.face.b).rz(s*.47f*A.frown);
 float b=A.blink,glare=A.frown;
 if(normal.dot(eye)<.015f)return;float height=.118f*(1-.43f*glare)*(1-.97f*b);
 V o=base+normal*(.023f-.077f*sm(.70,.10,normal.dot(eye)))-m.b*(.016f*glare+.011f*b);
 if(dazed){
  for(int i:{-1,1}){
   V origin=o+normal*.115f;
   V d=(m.a+m.b*float(i))*.086f;
   tube(origin-d,origin+d,.028f,.028f,{37,21,21});
  }
  return;
 }
 if(b<.98f){
 solid(o,{.125f,height+.004f,.065f},m,[&](V p,V n,V d){
 float border=sm(.64,.92,sq(d.x)+sq(d.y));float g=sat(n.dot(halfv));
 float shine=powf(g,69.f),reflect=sm(.02,.83,n.y);
 V c=mix(V{12,10,17},V{58,35,22},border)+V{28,33,40}*reflect+V{16,15,18}*sq(1-sat(n.dot(eye)));
 return c+white*(.68f*shine+.24f*powf(g,22.f));},32);
 if(height>.040f&&normal.dot(eye)>.2f){
 V gl=o+normal*.056f+eye*.026f+up*(height*.32f)-X*.019f;
 ball(gl,{.022f,.020f,.017f},R(),V{222,232,240},.8f);
 ball(gl+X*.027f-up*.013f,{.007f,.007f,.007f},R(),V{175,200,209},.8f);
 }}
 for(int j:{1,-1}){
 V p0;for(int k=0;k<=35;k++){
 float t=k/17.5f-1,arc=sqrtf(sat(1-t*t));
 V p=o+m*V{t*.129f,j*height*arc*(j>0?1-.20f*glare:1)-.033f*b*arc,.012f+.045f*arc*(j>0?.64f:.37f)};
 if(k)line(p0,p,{30,22,24},j>0?.017f:.012f);
 p0=p;}}
}
V beaktip;
void bill(){
 for(int j:{-1,1}){
 R m=A.face.rx(j>0?.022f-A.mouth*.33f:.023f+A.mouth*.61f);
 V o=A.head+A.face*V{0,-.101f,.63f};
 float length=j>0?1.034f:1.014f;
 if(j==1)beaktip=o+m*V{0,-.015f,length};
 surface(64,54,[&](float u,float v){
 float t=2*pi*u,cs=cosf(t),sn=sinf(t),q=powf(1-v,.81f);
 float h=sn>0?(j==1?.137f:.082f):.009f;
 V d{cs*.183f*q,j*(.003f+sn*h*q-.011f*v*v),length*v};
 V n=m*V{cs,j*sn*(.183f/h),.17f};n=n.unit();
 V c=j==1?V{61,58,65}:mix(V{183,84,51},V{59,53,60},sm(.26,.93,v));
 if(sn<0)c=V{76,31,27}+V{43,22,17}*sm(.12,.77,v);
 else if(j>0){c=c+V{41,41,45}*powf(sat(sn),22.f)+V{19,16,14}*sm(.18f,.005f,sn);c=c*(.96f+.038f*sinf(100*u+23*v)*sinf(v*89+34*u));}
 V p=o+m*d;return Vertex{p,shade(p,n,c,.165f)*(1-.32f*sm(.25f,.02f,v))};});
 if(j==1)for(float s:{-1.f,1.f})ball(o+m*V{s*.077f,.096f,.243f},{.016f,.009f,.038f},m.rx(.15f).rz(-.43f*s),{44,35,38},.04f);
 }
}
// Secondary controllers are disabled for the film camera.
float wingFlap=0, wingCover=0, stride=0, stridePhase=0, airborneBlend=1, legHop=0, plume=0;
bool acting=false;
void wing(int s){
 float op=A.open,sw=A.sweep;
 V root=A.center+A.body*V{.813f*s,.261f,.246f};
 V out=V{s*(.18f+op*.83f),-.76f+op*.57f+sw,-.59f-op*.36f}.unit();
 if(wingFlap!=0)out=mix(out,V{s*1.08f,wingFlap,-.53f}.unit(),airborneBlend).unit();
 if(wingCover>0)out=mix(out,V{-.40f*s,.27f,.99f},wingCover).unit();
 V axis=A.body*out;
 V flat=A.body*V{.0f,.69f,-.73f};
 V w=axis.cross(flat).unit(),u=w.cross(axis).unit();
 R m{u,w,axis};if(m.b.dot(A.body.a)*s<0){m.b=-m.b;m.a=-m.a;}
 float radius=.59f+.17f*op;
 fur(root+axis*(radius*.63f),{.392f,.19f,radius},m,44500,s+23,.083f,0,V{20,78,106},{0,0,1});
 for(int j=0;j<6;j++){
 float k=(j-2.5f)*.148f;
 R q=m.ry(k*(.9f+op*.42f));float l=(.93f+.42f*op)*(1-.25f*abs(k));
 V a=root+m.b*.112f+q.c*(l*.65f)+q.a*(k*.36f);
 fur(a,{.137f,.103f,l*.51f},q,9000,44+j*3+s,.055f,0,mix(V{38,111,142},V{19,58,90},j*.15f),{0,0,1});
 }
 fur(root+m.b*.10f+axis*.274f,{.355f,.172f,.43f},m,28200,77+s,.083f,0,V{21,88,113},{0,0,1});
 for(int j=0;j<4;j++){
 float k=(j-1.5f)*.136f;
 V p=root+m*V{k,.286f-k*k,.414f+.085f*sinf(j*9)};
 fur(p,{.043f,.032f,.102f},m,1380,128+j*5+s,.028f,0,azure,{0,0,1});
 }
}
const V coral{241,127,87};
void foot(int s){
 float walk=A.lift*(s==1)+.54f*hump(1.27,1.53)*(s==-1),t=A.stomp,sit=A.shock;
 if(acting)walk=stride*max(0.f,s*sinf(stridePhase));
 R yaw=R().ry(A.yaw*rd);
 V o=A.center+yaw*V{.40f*s,0,.25f+walk*.50f};
 o.y=.068f+walk*.257f;
 float dx=(s==1?.32f*S(.77,1.24):.32f*S(1.27,1.53))-.32f*S(.75,1.38);
 if(acting){
  // Walking covers 70 pt/s at 18 fps. The planted foot cancels that translation
  // for six frames, and the returning foot swings through a smooth arc.
  float phase=fmodf(stridePhase/(2*pi)+(s<0?.5f:0.f),1.f);
  float swing=phase<.5f?sm(0,.5f,phase):1.f;
  float local=phase<.5f?(-1-4*phase+4*swing):(3-4*phase);
  float halfStep=(70.f/3.f)*.5f*3.86f/160.f/sinf(55*rd);
  dx=0;o=A.center+yaw*V{.39f*s,0,.23f+stride*halfStep*local};
  o.y=.068f+walk*.239f+legHop;
 }
 o.x+=dx-(acting?0.f:.13f)*walk;
 if(!acting)o.z+=.166f*walk;
 V inAir=A.center+A.body*V{.48f*s,-.65f,-.72f};
 o=mix(o,inAir,t);
 V seated=A.center+yaw*V{.425f*s,0,.774f};seated.y=.048f;
 o=mix(o,seated,sit);feet[(s+1)/2]=o;
 V hip=A.center+A.body*V{.393f*s,-.61f,-.008f};
 tube(hip,o,.095f,.058f,coral);
 ball(o,{.085f,.063f,.086f},yaw,coral,.13f);
 R m=yaw.rx(-1.085f*sit-.66f*walk+.65f*t).ry(.23f*s);
 for(int i:{-1,0,1}){
 R q=m.ry(.54f*i);
 float l=i==0?.277f:.201f;
 V e=o+q*V{0,-.012f,l*.7f},p=o+q*V{0,-.036f,l*.96f};
 tube(o,e,.048f,.041f,coral);ball(e,{.043f,.042f,.043f},q,coral,.145f);
 tube(e,p,.042f,.028f,coral);ball(p,{.029f,.028f,.031f},q,coral,.1f);
 tube(p,p+q*V{0,-.020f,.042f},.026f,.004f,{247,186,144});}
}
void bird(){
 float squash=.095f*A.fold+.067f*A.land-.021f*A.shock;
 for(int s:{-1,1})foot(s);
 for(int j=-1;j<=1;j++)fur(A.center+A.body*V{j*.119f,-.20f,-.81f},{.12f,.094f,.304f},A.body.ry(-.15f*j),6200,132+j,.064f,0,darkblue,{0,0,-1});
 fur(A.center,{.97f+squash+plume,.872f-squash+plume*.53f,.924f+plume},A.body,285000,9,.138f+plume*.83f,2);
 for(int s:{-1,1})wing(s);
 fur(A.head,heads,A.face,368000,3,.138f+plume*.37f,1);
 if(A.wet>0){
 RNG rng{962934};for(int i=0;i<28;i++){
 float a=i*2.4f,v=.26f+.715f*rng.f(),s=sqrtf(1-v*v);
 V d{cosf(a)*s,v,sinf(a)*s};
 V p=A.head+A.face*(heads*d);
 V out=A.face*d;V k0=out*.112f+Y*.046f;V go=V{.181f*(d.x>0?1.f:-1.f),.035f,0}+rng.vec()*.055f;
 V travel=(go+out*(.032f+.13f*rng.f())-Y*(.084f+.084f*rng.f()))*A.wet;
 for(int j=0;j<80;j++){
 V o=p+rng.vec()*.039f;
 V m=k0+rng.vec()*.029f,off=travel+rng.vec()*.018f-(o-p)*.93f;
 V c=mix(petrol,V{21,64,86},rng.f())*(.90f+.46f*rng.f());
 if(rng.f()>.90)c=c+V{50,58,56};
 for(int f=1;f<=12;f++){
 float u=f/12.f;
 V q=o+m*(u*(1-u)*2.92f)+off*u+Y*(.092f*u-.098f*u*u*u)+X*(.009f*sinf(u*8+i));
 q=o+(q-o)*A.wet;
 float u0=(f-1)/12.f;V p0=o+m*(u0*(1-u0)*2.92f)+off*u0+Y*(.092f*u0-.098f*u0*u0*u0)+X*(.009f*sinf(u0*8+i));
 strand(screen(o+(p0-o)*A.wet),screen(q),c,c,1,.76f);}}}}

 for(int s:{-1,1})eyeball(s);
 bill();
}
void floorPlane(){
 for(int y=0;y<H;y++){
 float z=((y-H*.5f)/scale-viewy)/eye.y;
 for(int x=0;x<W;x++){
 float a=(x-W*.5f)/scale+viewx;
 float d=oval(a-A.x-.21f,z-A.center.z+.18f,1.29f,.82f),e=oval(a-A.x,z-A.center.z,.81f,.66f);
 float f=sat(1.6f-A.y);
 float ao=.18f*expf(-d*1.25f)+.54f*f*expf(-e*1.72f);
 V c=V{255,249,241}-V{8,14,15}*(.5f+sq(float(x)/W-.52f)+sq(float(y)/H-.41f)) -V{122,144,154}*ao;
 img[y*W+x]={c,z*eye.z};
 }}
}
void water();
void fish();
void contactShadows();
int sprite(int,char**);
int main(int argc,char**argv){
 if(argc>1 && string(argv[1])=="sprite") return sprite(argc,argv);
 int frame=atoi(argv[1]);timeS=frame/30.f;AA=atoi(argv[2]);W=atoi(argv[3])*AA;H=W*2/3;hairScale=atof(argv[4]);
 img.resize(W*H);
 vector<V> exposure(W*H/(AA*AA));
 int N=(argc>6?atoi(argv[6]):1);
 for(int pass=0;pass<N;pass++){
 float motion=(frame>50 && frame<112)?.094f:.105f;
 timeS=(frame+motion*(pass-(N-1)*.5f))/30.f;
 A.init();
 eye={0,sinf(angle),cosf(angle)};up={0,eye.z,-eye.y};halfv=(eye+L).unit();
 viewx=-.130f+.970f*S(1.57,2.89)-.531f*S(3.26,4.36);viewy=.964f+.577f*hump(1.78,2.53)-.099f*A.land+.064f*A.shock;
 scale=W/(5.84f+.85f*S(1.57,2.17)-.78f*S(2.91,3.78)-1.04f*S(3.65,5.52));
 floorPlane();bird();contactShadows();fish();water();fprintf(stderr,"%d tip %f %f %f\n", frame,beaktip.x,beaktip.y,beaktip.z);
 int index=0;
 for(int y=0;y<H;y+=AA)for(int x=0;x<W;x+=AA){
 V c{};for(int j=0;j<AA;j++)for(int i=0;i<AA;i++)c=c+img[(y+j)*W+x+i].c;
 exposure[index]=exposure[index]+c*(1.f/(N*AA*AA));++index;}
 }
 vector<unsigned char> bytes;bytes.reserve(W*H*3/AA/AA);
 int j=0;for(auto c:exposure){
 float grain=1.1f*(hash1(j++)-.5f);
 for(float v:{c.x,c.y,c.z})bytes.push_back((unsigned char)clamp(v+.5f+grain,0.f,255.f));}
 png_image png{};png.version=PNG_IMAGE_VERSION;png.width=W/AA;png.height=H/AA;png.format=PNG_FORMAT_RGB;png.flags=PNG_IMAGE_FLAG_FAST;
 png_image_write_to_file(&png,argv[5],0,bytes.data(),0,NULL);
}
#include "pond.h"

#include "sprites.h"

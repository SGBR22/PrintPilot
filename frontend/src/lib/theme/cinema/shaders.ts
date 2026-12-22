/** Шейдеры сцен. Общие функции и uniform-ы описаны в `gl.ts`. */

/** Чёрная дыра: луч из каждой точки экрана искривляется в метрике Шварцшильда. */
export const HORIZON = `
float n3(vec3 p){return mix(vn(p.xy+floor(p.z)*17.3),vn(p.xy+floor(p.z)*17.3+17.3),smoothstep(0.,1.,fract(p.z)));}
float gas(float r,float a,float t){float w=a+t*7./pow(r,1.5);vec2 c=vec2(cos(w),sin(w));
 return .55*n3(vec3(r*2.6,c*1.7+3.))+.3*n3(vec3(r*7.,c*2.6+9.))+.2*n3(vec3(r*17.,c*4.+5.));}
vec4 disk(vec3 p,vec3 d){float r=length(p.xz);if(r<2.5||r>11.)return vec4(0);
 float a=atan(p.z,p.x),k=T*(.16+.12*busy),f=fract(k*.12),g=fract(k*.12+.5);
 float n=mix(gas(r,a,f*8.3+20.),gas(r,a,g*8.3+20.),abs(f*2.-1.));
 n=pow(smoothstep(.24,.86,n),1.5);
 float edge=smoothstep(2.5,3.1,r)*smoothstep(11.,5.,r);
 vec3 v=normalize(vec3(-p.z,0,p.x));float b=pow(1./(1.+.52*dot(v,d)*sqrt(3./r)),2.3);
 vec3 c=mix(vec3(1.,.30,.07),vec3(1.,.80,.56),clamp(3.4/r*b*.75,0.,1.));
 return vec4(c*n*edge*b*(17./(r*r))*(1.+.35*busy),clamp(n*edge*1.5,0.,.96));}
vec3 stars(vec3 d){vec3 c=vec3(0);vec2 q=vec2(atan(d.z,d.x),asin(clamp(d.y,-1.,1.)));
 for(int i=0;i<3;i++){vec2 g=q*(26.+float(i)*31.),id=floor(g),h=h22(id+float(i)*91.),f=fract(g)-.15-.7*h;float s=h21(id+7.+float(i));
  c+=smoothstep(.055,.0,length(f))*pow(s,9.)*2.4*mix(vec3(1.,.82,.66),vec3(.72,.85,1.),h.x);}
 float b=fbm(q*vec2(1.6,4.)+4.)*exp(-pow((q.y-.25*sin(q.x*1.3))*2.6,2.));return c+vec3(.10,.072,.055)*b*b*2.6;}
void main(){vec2 uv=(gl_FragCoord.xy-R*vec2(.64,.5))/R.y;
 float az=(M.x-.5)*.5+T*.006,el=.13+(M.y-.5)*.16;vec3 ro=16.*vec3(sin(az)*cos(el),sin(el),cos(az)*cos(el));
 vec3 w=normalize(-ro),s=normalize(cross(w,vec3(.16,1,0))),d=normalize(uv.x*s+uv.y*cross(s,w)+1.25*w);
 vec3 p=ro,v=d,c=vec3(0);float a=1.,h2=dot(cross(p,v),cross(p,v));bool fell=false;p+=v*(4.+h21(gl_FragCoord.xy)*.05);
 for(int i=0;i<150;i++){float r=length(p);if(r<1.02){fell=true;break;}if(r>19.&&dot(p,v)>0.)break;
  float dt=clamp((r-.85)*.13,.02,.75);vec3 q=p;v-=1.5*h2*p/pow(r,5.)*dt;p+=v*dt;
  if(p.y*q.y<0.){vec4 k=disk(mix(q,p,q.y/(q.y-p.y)),normalize(v));c+=a*k.rgb;a*=1.-k.a;if(a<.03)break;}}
 if(!fell)c+=a*stars(normalize(v));
 c=pow(aces(c*.92),vec3(.4545));
 // Светлый режим — негатив астрономической фотопластинки.
 float l=dot(c,vec3(.3,.59,.11));vec3 neg=mix(vec3(.925,.905,.865),vec3(.10,.085,.075),pow(l,.85));
 c=mix(neg,c,dark);o=vec4(c+(h21(gl_FragCoord.xy+fract(T)*61.)-.5)*.022,1);}`;

/** Толща воды: лучи сверху, взвесь и планктон, который вспыхивает у курсора. */
export const ABYSS = `
vec3 jelly(sampler2D s,vec2 p,vec2 at,float w,float r,float ph,float k){w*=min(R.x/R.y*.44,.74);at.x*=R.x/R.y;
 p-=at+vec2(.5*w,.7*w)+vec2(sin(T*.11+ph)*.03,sin(T*.15+ph*2.)*.06);r+=sin(T*.13+ph)*.05;p=mat2(cos(r),-sin(r),sin(r),cos(r))*p;
 vec2 u=p/vec2(w,1.4*w)+.5;if(any(greaterThan(abs(u-.5),vec2(.5))))return vec3(0);return textureLod(s,u,0.).rgb*k;}
float cau(vec2 p){float s=0.,a=1.;for(int i=0;i<4;i++){float f=float(i);p+=vec2(sin(p.y*1.3+T*.5+f*1.7),cos(p.x*1.2-T*.42+f*2.1))*.62;s+=a*pow(1.-abs(sin(p.x+f)*cos(p.y-f)),7.);p=p*1.45+2.;a*=.62;}return s;}
void main(){vec2 uv=gl_FragCoord.xy/R,q=uv;q.x*=R.x/R.y;float up=uv.y;
 vec3 deep=mix(vec3(.0015,.008,.020),vec3(.008,.085,.130),pow(up,1.7)),day=mix(vec3(.02,.20,.30),vec3(.22,.66,.72),pow(up,1.15));
 vec3 c=mix(day,deep,dark);
 vec2 l=q-vec2(R.x/R.y*.62,1.35);float an=atan(l.x,-l.y);
 float ray=smoothstep(.35,.95,vn(vec2(an*9.+T*.06,T*.09)))*.65+smoothstep(.4,1.,vn(vec2(an*23.-T*.09,T*.12+4.)))*.4;
 c+=ray*pow(up,2.2)*exp(-an*an*1.4)*mix(vec3(.42,.62,.56),vec3(.03,.15,.19),dark);
 c+=cau(vec2(q.x*3.2,up*7.-3.))*pow(up,2.6)*mix(vec3(.17,.23,.20),vec3(.006,.030,.034),dark);
 c*=.86+.28*fbm(q*2.2+vec2(T*.02,-T*.03));
 vec2 m=vec2(M.x*R.x/R.y,1.-M.y);
 for(int i=0;i<5;i++){float f=float(i),s=5.+f*4.5;vec2 g=q*s+vec2(sin(T*.10+f*2.)*.7-(M.x-.5)*(1.6-f*.25),T*(.10+.05*f)+(M.y-.5)*(1.-f*.15)),id=floor(g),h=h22(id+f*37.);
  vec2 w=fract(g)*(1.-fract(g))*4.;vec2 e=fract(g)-.2-.6*h-.1*vec2(sin(T*.7+h.x*40.),cos(T*.6+h.y*40.));float z=.012+.05*h.x*h.x,k=step(.45,h21(id+f*11.));
  float near=exp(-pow(length(q-m)*4.2,2.)),dt=smoothstep(z*(1.7+1.5*step(4.,f)),0.,length(e)*(1.+.0*f));
  c+=k*dt*(mix(vec3(.25,.32,.30),vec3(.05,.10,.11),dark)*(.4+h.y)+near*vec3(.10,.95,.78)*(1.4+.6*sin(T*3.+h.x*30.)));
  c+=k*near*exp(-dot(e,e)*30.)*smoothstep(0.,.5,w.x)*smoothstep(0.,.5,w.y)*vec3(.0,.10,.085)*dark;}
 c=mix(pow(c,vec3(.72)),pow(aces(c*1.5),vec3(.4545)),dark);
 vec2 s=vec2(q.x,1.-uv.y);vec3 j=jelly(t0,s,vec2(.58,.04),1.,.157,0.,1.);
 j=max(j,jelly(t1,s,vec2(.20,.40),.53,-.244,2.,.75));j=max(j,jelly(t1,s,vec2(.45,.02),.28,.314,4.,.42));j=max(j,jelly(t0,s,vec2(.86,.56),.35,-.349,5.,.5));
 c=1.-(1.-c)*(1.-j);o=vec4(c+(h21(gl_FragCoord.xy+fract(T)*61.)-.5)*.02,1);}`;

/** Запотевшее окно: капли преломляют расфокусированный город. */
export const RAIN = `
vec3 city(vec2 u,float lod){vec2 s=vec2(1600,1000);float a=(R.x/R.y)/(s.x/s.y);u=(u-.5)*(a>1.?vec2(1,1./a):vec2(a,1))*.94+.5+vec2((M.x-.5)*-.02+sin(T*.05)*.006,0);
 vec3 c=vec3(0);float r=exp2(lod)/s.x*.75;for(int i=0;i<8;i++){float a=float(i)*.785+.3;c+=textureLod(t0,vec2(u.x,1.-u.y)+vec2(cos(a),sin(a)*1.6)*r*(i%2==0?1.:.5),lod).rgb;}return c/8.;}
vec2 run(vec2 u,float s,float sd){vec2 g=vec2(7.,1.25)*s;vec2 p=u*g;float cx=floor(p.x),h=h11(cx*7.13+sd);p.y+=h*17.+T*(.05+.09*h);
 vec2 id=vec2(cx,floor(p.y)),f=fract(p)-.5;vec2 r=h22(id+sd*3.);if(r.x>.72)return vec2(0);
 float t=fract(T*(.05+.06*r.y)+r.x*9.),y=.40-.80*(smoothstep(.12,.55,t)*.55+smoothstep(.62,.95,t)*.45);
 float wig=sin(u.y*31.+r.x*40.)*.07+sin(u.y*73.+r.y*9.)*.03,x=(r.y-.5)*.5+wig,on=smoothstep(0.,.08,t)*smoothstep(1.,.96,t);
 vec2 e=(f-vec2(x,y))/g*vec2(1,.86);float rad=(.0125+.010*r.x)/s,q=length(e*vec2(1,e.y>0.?.62:1.))/rad,d=q<1.?sqrt(1.-q*q):0.;
 float above=step(y,f.y)*smoothstep(.5,.36,f.y),tr=above*smoothstep(rad*.72,rad*.35,abs(e.x));
 float bn=floor(u.y*88.*s),by=(fract(u.y*88.*s)-.5)/(88.*s),bx=(h11(bn+cx*3.)-.5)*rad*.5,br=rad*.32*h11(bn*1.7+cx),b=length(vec2(e.x-bx,by))/br;
 d=max(d,above*(b<1.?.5*sqrt(1.-b*b):0.));return vec2(d*rad*on,tr*on);}
float dots(vec2 u,float s,float sd){vec2 g=u*s,id=floor(g),r=h22(id+sd);float k=h21(id+sd+5.),l=fract(T*.03*(.4+k)+k*7.),rad=(.10+.26*k*k)/s*smoothstep(0.,.25,l)*smoothstep(1.,.86,l);
 float q=length((fract(g)-.25-.5*r)/s)/max(rad,1e-5);return q<1.?sqrt(1.-q*q)*rad*step(.35,r.x):0.;}
vec2 field(vec2 u){vec2 a=run(u,1.,1.),b=run(u*1.0+3.1,1.7,8.),c=run(u+7.7,2.7,21.);float t=max(a.y,max(b.y,c.y));
 float s=max(dots(u,17.,2.),max(dots(u+.37,34.,9.),dots(u+.71,62.,14.)*.8))*(1.-t);return vec2(max(max(a.x,b.x),max(c.x,s)),t);}
void main(){vec2 uv=gl_FragCoord.xy/R,q=vec2(uv.x*R.x/R.y,uv.y);float e=1.1/R.y;
 vec2 f=field(q);float dx=field(q+vec2(e,0)).x,dy=field(q+vec2(0,e)).x;vec2 n=vec2(dx-f.x,dy-f.x)/e;n/=1.+length(n);
 float w=smoothstep(.08,.62,texture(wipe,vec2(uv.x,1.-uv.y)).r),drop=smoothstep(.0,.0016,f.x),clear=max(max(drop,f.y*.85),w);
 vec3 fog=city(uv,5.4),c=mix(fog*.80+mix(vec3(.17,.18,.185),vec3(.020,.028,.036),dark),city(uv,.6),clear);
 vec3 r=city(uv-n*.34,1.2);float rim=smoothstep(.35,.95,length(n));
 r=r*(1.28-.85*rim)+pow(max(0.,dot(normalize(vec3(-n,.55)),normalize(vec3(-.45,.75,.6)))),26.)*mix(.55,.5,dark);
 c=mix(c,r,drop);c*=1.-.34*dot(uv-.5,uv-.5)*2.;c=mix(c,pow(c,vec3(1.12))*1.75,dark);
 o=vec4(c+(h21(gl_FragCoord.xy+fract(T)*61.)-.5)*.02,1);}`;

/** Полярное сияние над горами, отражение в озере и снег. t0 — горы, t1 — ели. */
export const POLAR = `
const float HZ=.5745;
float band(vec2 p,float t){p.x+=.8*(.55*vn(p*.42+t*.05)+.3*vn(p*.9+t*.05+3.));float a=p.y+1.15*sin(p.x*.62+t*.11)+.5*sin(p.x*1.43-t*.16+1.)+.9*(vn(p*.55+vec2(t*.06,2.))-.5);
 float s=exp(-abs(a)*5.5)+.75*exp(-abs(a-2.3+.6*sin(p.x*.5+t*.07))*4.6)+.5*exp(-abs(a+2.7)*4.);return s*(.35+.95*vn(vec2(p.x*7.+t*.35,p.y*.7)))*smoothstep(.12,.62,vn(p*.33+vec2(-t*.04,7.)));}
vec3 aur(vec3 d,int n){if(d.y<.01)return vec3(0);vec3 c=vec3(0);float t=T*(.8+.5*busy),j=h21(gl_FragCoord.xy);for(int i=0;i<n;i++){float k=(float(i)+j)/float(n),h=1.15+k*k*1.75;vec2 p=d.xz/(d.y+.10)*h;
  vec3 e=mix(vec3(.10,1.,.42),mix(vec3(.05,.62,.72),vec3(.62,.10,.13),smoothstep(.55,1.,k)),smoothstep(.12,.75,k));c+=band(p*1.05,t)*e*exp(-k*2.7)*smoothstep(0.,.05,k);}return c*4.25/float(n)*smoothstep(.01,.24,d.y);}
vec3 sky(vec2 q,float y,int n_){vec3 d=normalize(vec3(q.x*1.15+(M.x-.5)*.10,y*1.25+.02,1.));
 vec3 n=mix(vec3(.010,.052,.066),vec3(.002,.008,.022),smoothstep(0.,.55,y));vec2 g=q*70.,id=floor(g),h=h22(id);n+=pow(h21(id+3.),22.)*smoothstep(.13,0.,length(fract(g)-.2-.6*h))*(.7+.5*sin(T*2.+h.x*50.))*vec3(.8,.92,1.)*1.6;
 if(dark>.5)n+=aur(d,n_);float cl=fbm(vec2(q.x*1.7+T*.008,y*6.)+3.);vec3 day=mix(vec3(.98,.80,.66),mix(vec3(.62,.76,.87),vec3(.34,.53,.73),smoothstep(.2,.6,y)),smoothstep(0.,.24,y));day=mix(day,vec3(.99,.93,.88),smoothstep(.45,.85,cl)*.6);
 return mix(day*day,n,dark);}
void main(){vec2 uv=gl_FragCoord.xy/R;float as=R.x/R.y,ia=1.6,z=as>ia?1.:as/ia;vec2 im=vec2((uv.x-.5)*z+.5,1.-uv.y);if(as>ia)im.y=1.-uv.y*ia/as;im.x+=(M.x-.5)*-.006;
 vec2 q=vec2((im.x-.5)*ia,0);float y=HZ-im.y;vec3 c;
 vec4 f=texture(t1,im+vec2((M.x-.5)*-.016,0));
 // Небо считается только там, где его не закрывают горы и ели.
 if(f.a>.995)c=vec3(0);
 else if(y>0.){vec4 r=textureLod(t0,im,0.);c=r.a>.995?vec3(0):sky(q,y,24);c=mix(c,r.rgb/max(r.a,.01)*r.rgb/max(r.a,.01)*mix(1.05,1.15,dark),r.a);
  c=mix(c,mix(vec3(.80,.74,.70),vec3(.020,.085,.085),dark),.45*exp(-y*26.));}
 else{float s=-y,k=1./(s+.018);vec2 rp=vec2(vn(vec2(q.x*30.*(.3+k*.02),k*7.+T*.5))-.5,vn(vec2(q.x*9.,k*11.-T*.8))-.5);float ry=s*.96+rp.y*(.012+s*.12);vec2 p=vec2(q.x+rp.x*.012,0);
  c=sky(p,max(ry,.002),12);vec4 r=textureLod(t0,vec2(im.x+rp.x*.006,HZ-max(ry,.004)),1.5);c=mix(c,r.rgb/max(r.a,.01)*r.rgb/max(r.a,.01),r.a);c*=mix(.80,.62,dark)-.12*s;c=mix(c,mix(vec3(.55,.62,.68),vec3(.012,.05,.055),dark),.35*exp(-s*30.));}
 vec3 fc=f.rgb/max(f.a,.01);c=mix(c,fc*fc,f.a);
 for(int i=0;i<4;i++){float k=float(i),s=9.+k*7.;vec2 g=vec2(uv.x*as,uv.y)*s+vec2(sin(T*.25+k)*.8+T*.12*(1.+k*.2),T*(.75+.12*k)),id=floor(g),h=h22(id+k*19.);c+=step(.62,h21(id+k))*smoothstep(.07+.05*h.x,0.,length(fract(g)-.2-.6*h))*mix(vec3(.34),vec3(.16,.21,.20),dark)*(.4+.6*h.y);}
 c=mix(pow(c,vec3(.5)),pow(aces(c*1.25),vec3(.4545)),dark);o=vec4(c+(h21(gl_FragCoord.xy+fract(T)*61.)-.5)*.018,1);}`;

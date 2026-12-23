/* Żywe Słońce: zdjęcie NASA przepuszczone przez shader. Położenie, barwy i koronę ustawia strona. */
const WIERZCHOLKI = `#version 300 es
in vec2 p;void main(){gl_Position=vec4(p,0,1);}`;
const PUNKTY = `#version 300 es
precision highp float;
out vec4 o;
uniform vec2 R;uniform float T,B,E,J,Q;uniform vec3 S;uniform sampler2D M;uniform vec3 K[5];uniform float F[15];uniform vec2 G;
float h(vec2 p){p=fract(p*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float n(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);
return mix(mix(h(i),h(i+vec2(1,0)),f.x),mix(h(i+vec2(0,1)),h(i+1.),f.x),f.y);}
float fb(vec2 p){return n(p)*.55+n(p*2.03+7.)*.3+n(p*4.1+3.)*.15;}
vec3 barwa(float x){x=clamp(x,0.,1.)*4.;int i=int(min(floor(x),3.));float f=x-float(i);
return mix(K[i],K[i+1],f);}
/* wzmocnienie pasma w tej kolumnie ekranu; G to środki skrajnych pasm, a za nimi trwa ich wartość */
float pasmo(float x){x=clamp((x-G.x)/(G.y-G.x)*14.,0.,14.);
float s=0.;for(int i=0;i<15;i++){float d=x-float(i);s+=F[i]*exp(-d*d*2.4);}return s;}
/* tarcza i korona ze zdjęcia; d to odległość od środka w promieniach */
float tarcza(vec2 d){
float r=length(d),wys=pasmo(gl_FragCoord.x);
/* powierzchnia wrze: dwie kopie zniekształcenia na zmianę, żeby obraz nie odpływał */
float a=fract(T*.045),b=fract(T*.045+.5);
vec2 f=vec2(fb(d*6.+T*.03),fb(d*6.+40.-T*.03))-.5;
vec2 g=normalize(d+1e-4)*smoothstep(.97,1.3,r)*.08+f*.05*(1.-.45*smoothstep(1.,1.3,r));
/* korona sięga dalej tam, gdzie pasmo jest podniesione */
float dal=max(r-1.,0.)/max(.25,1.+wys+E*.4),rk=r>1.?1.+dal:r,c=cos(Q),q=sin(Q);
vec2 e=d/max(r,1e-4)*rk*.3985;e=mat2(c,q,-q,c)*e;g=mat2(c,q,-q,c)*g;
vec2 s=.5+e;
float v=mix(texture(M,s-g*a*.4).r,texture(M,s-g*b*.4).r,abs(a*2.-1.));
v*=smoothstep(0.,.09,min(min(s.x,1.-s.x),min(s.y,1.-s.y)));
v=max(v-.03,0.)*1.06;
v+=.13*smoothstep(.8,1.,r)*exp(-dal*7.)+.2*exp(-dal*2.6)*smoothstep(.97,1.06,r);
return v*(.92+.17*fb(d*3.+vec2(0,T*.05)));}
/* to samo Słońce z bliska i bez ostrości: płynące plamy pod treścią strony */
float plamy(vec2 p){
float t=T*.05;p*=.85;
vec2 w=vec2(n(p+t),n(p+vec2(5.2,1.3)-t));
w=vec2(n(p+w*1.5+vec2(1.7,9.2)+t*.7),n(p+w*1.5+vec2(8.3,2.8)-t*.6));
/* najwyżej połowa palety, żeby biały tekst wszędzie miał kontrast */
return .16+.37*smoothstep(.12,.9,n(p*.8+w*1.9+vec2(3.1,.4)));}
void main(){
vec2 px=vec2(gl_FragCoord.x,R.y-gl_FragCoord.y);float v=0.;
if(B<1.)v=tarcza((px-S.xy)/S.z);
if(B>0.)v=mix(v,plamy(px/max(R.x,R.y)*2.2),B);
o=vec4(barwa(v*J)+(h(gl_FragCoord.xy+fract(T)*61.)-.5)/110.,1);}`;

export function slonce(plotno, obraz) {
  const gl = plotno.getContext('webgl2', {
    antialias: false,
    alpha: false,
    powerPreference: 'low-power',
    failIfMajorPerformanceCaveat: true,
  });
  if (!gl) return null;
  const program = gl.createProgram();
  for (const [rodzaj, kod] of [
    [gl.VERTEX_SHADER, WIERZCHOLKI],
    [gl.FRAGMENT_SHADER, PUNKTY],
  ]) {
    const s = gl.createShader(rodzaj);
    gl.shaderSource(s, kod);
    gl.compileShader(s);
    gl.attachShader(program, s);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    console.error(
      gl
        .getAttachedShaders(program)
        .map((s) => gl.getShaderInfoLog(s))
        .join('\n')
    );
    return null;
  }
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const p = gl.getAttribLocation(program, 'p');
  gl.enableVertexAttribArray(p);
  gl.vertexAttribPointer(p, 2, gl.FLOAT, false, 0, 0);
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, gl.RED, gl.UNSIGNED_BYTE, obraz);
  gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  const u = Object.fromEntries(
    ['R', 'T', 'B', 'E', 'J', 'Q', 'S', 'K', 'F', 'G'].map((n) => [
      n,
      gl.getUniformLocation(program, n),
    ])
  );
  const zera = new Float32Array(15);
  /** x, y, r w pikselach ekranu; barwy to 15 liczb 0–1; rozmycie 0–1 zamienia tarczę w płynące plamy. */
  return ({
    x,
    y,
    r,
    barwy,
    rozmycie = 0,
    jasnosc = 1,
    energia = 0,
    obrot = 0,
    korona = zera,
    pasma = [0, 1],
    t,
  }) => {
    const sz = plotno.width / plotno.clientWidth;
    gl.viewport(0, 0, plotno.width, plotno.height);
    gl.uniform2f(u.R, plotno.width, plotno.height);
    gl.uniform1f(u.T, t);
    gl.uniform1f(u.B, rozmycie);
    gl.uniform1f(u.Q, obrot);
    gl.uniform1f(u.E, energia);
    gl.uniform1f(u.J, jasnosc);
    gl.uniform3f(u.S, x * sz, y * sz, r * sz);
    gl.uniform3fv(u.K, barwy);
    gl.uniform1fv(u.F, korona);
    gl.uniform2f(u.G, pasma[0] * sz, pasma[1] * sz);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
}

const barwa = (paleta, x) => {
  const w = Math.min(1, Math.max(0, x)) * 4,
    i = Math.min(3, Math.floor(w));
  return [0, 1, 2].map((k) => {
    const [a, b] = [paleta[i * 3 + k], paleta[i * 3 + 3 + k]];
    return Math.round((a + (b - a) * (w - i)) * 255);
  });
};

/** To samo niebo bez WebGL (LibreWolf, stare sterowniki): tarcza to obrazek, a plamy i rozbłyski małe płótno pod nim. */
export function sloncePlaskie(niebo) {
  const plotno = document.createElement('canvas'),
    ctx = plotno.getContext('2d'),
    tarcza = niebo.querySelector('img').cloneNode();
  if (!ctx) return null;
  tarcza.className = 'tarcza';
  niebo.append(plotno, tarcza);
  const plama = (x, y, w, h, [r, g, b], a) => {
    ctx.setTransform(w, 0, 0, h, x, y);
    const kolor = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
    for (const [gdzie, ile] of [
      [0, 1],
      [0.35, 0.62],
      [0.7, 0.16],
      [1, 0],
    ])
      kolor.addColorStop(gdzie, `rgb(${r} ${g} ${b} / ${a * ile})`);
    ctx.fillStyle = kolor;
    ctx.fillRect(-1, -1, 2, 2);
  };
  return ({ x, y, r, barwy, rozmycie = 0, jasnosc = 1, obrot = 0, korona = [], pasma, t }) => {
    const W = niebo.clientWidth,
      H = niebo.clientHeight,
      s = 192 / W,
      h = Math.round(H * s);
    if (plotno.height !== h || plotno.width !== 192)
      Object.assign(plotno, { width: 192, height: h });
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.fillStyle = `rgb(${barwa(barwy, 0.17 * rozmycie * jasnosc).join(' ')})`;
    ctx.fillRect(0, 0, 192, h);
    if (rozmycie > 0) {
      const kolor = barwa(barwy, 0.47 * jasnosc);
      for (let i = 0; i < 4; i++)
        plama(
          96 + 100 * Math.sin(t * 0.041 * (1 + i * 0.23) + i * 1.9),
          h / 2 + h * 0.62 * Math.cos(t * 0.053 * (1 + i * 0.17) + i * 2.6),
          70 + 14 * i,
          h * (0.5 + 0.08 * i),
          kolor,
          0.5 * rozmycie
        );
    }
    const krok = (pasma[1] - pasma[0]) / 14;
    korona.forEach((sila, i) => {
      const px = pasma[0] + krok * i,
        bok = r * r - (px - x) ** 2;
      if (sila < 0.02 || rozmycie === 1 || bok < 0) return;
      const wys = Math.min(r * 0.3, H * 0.55) * (0.35 + sila),
        dol = y + Math.sqrt(bok) * (y > H / 2 ? -1 : 1);
      plama(
        px * s,
        dol * s,
        krok * s,
        wys * s,
        barwa(barwy, 0.7),
        Math.min(1, sila) * (1 - rozmycie)
      );
    });
    tarcza.style.opacity = (1 - rozmycie) * jasnosc;
    // promień tarczy na obrazku to 0,375 jego szerokości
    tarcza.style.transform = `translate(${x}px,${y}px) translate(-50%,-50%) rotate(${obrot - 2.2}rad) scale(${r / 0.375 / 1600})`;
  };
}

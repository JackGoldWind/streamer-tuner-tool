// Palabras con las que los juegos llaman a sus ajustes, para leer nombres como `bUseVSync`,
// `shadow_quality` o `LIGHTSHAFTQUALITY`.

/** Abreviaturas y palabras pegadas. */
export const SHORT: Record<string, string> = Object.fromEntries(
  `ao=ambient occlusion;ssao=ambient occlusion;hbao=ambient occlusion;gtao=ambient occlusion;cacao=ambient occlusion;ambientocclusion=ambient occlusion;aa=anti aliasing;antialias=anti aliasing;antialiasing=anti aliasing;alias=aliasing
fov=field of view;dof=depth of field;filed=field;lod=level of detail;vsync=vertical sync;framerate=frame rate;sfx=sound effects;se=sound effects;bgm=music;mus=music;snd=sound;vo=voice;mult=multiplier;dist=distance;res=resolution;reso=resolution;rezo=resolution;tex=texture;anim=animation
env=environment;environmental=ambience;hor=horizontal;vert=vertical;freq=frequency;stm=steam;lang=language;rtx=ray tracing;replays=replay;videos=movie;video=movie;intros=intro;buttons=button;sounds=sound;vibrations=vibration;maps=map;players=player;max=maximum;min=minimum;aniso=anisotropic;anisotropy=anisotropic;ssr=screen space reflections;rlr=reflections;ssgi=global illumination;gi=global illumination;ssss=subsurface scattering;sss=subsurface scattering;rt=ray tracing;raytracing=ray tracing;raytraced=ray tracing;dlssg=dlss frame generation
fg=frame generation;framegen=frame generation;framegeneration=frame generation;antilag=anti lag;colour=color;btn=button;cfg=settings;config=settings;sens=sensitivity;accel=acceleration;perf=performance;char=character;gfx=graphics;graph=graphics;graphic=graphics;refleshrate=refresh rate;reflesh=refresh
motionblur=motion blur;depthoffield=depth of field;fullscreen=full screen;windowed=window;globa=global;csm=cascaded shadows;cin=cinematic;speech=dialogue;voip=voice chat;hud=hud;coc=blur;mip=texture detail;mips=texture detail;nis=nvidia scaling;limite=limit;vrs=variable rate shading;shadowmap=shadow map
lensflare=lens flare;disp=display;num=number;gen=generation;shadowing=shadows;ps5=playstation 5;mem=memory;vram=video memory;cpu=processor;gpu=graphics card;fx=effects;sub=subtitles;ads=aim;fpp=first person;tpp=third person;fp=first person;tp=third person;deadzone=dead zone;rumble=vibration
maxfps=maximum fps;fpsmax=maximum fps;tweak=adjust;calib=calibration;cutscene=cinematic;cutscenes=cinematic;pov=field of view;lights=light;prepass=pre pass;glare=bloom;sh=ambient light;mb=megabytes;saves=save;npcs=npc`
    .split(/[;\n]/)
    .map((x) => x.split("=") as [string, string]),
);

/** Nombres: inglés|español|género (m, f, mp, fp). */
const NOUNS = `x audio|motor de sonido XAudio|m
detection|detección|f
options|opciones|fp
panel|panel|m
campaign|campaña|f
mapping|relieve|m
capture|captura|f
full frame rate in cut scenes|todos los FPS en las cinemáticas|m
horizontal resolution|ancho de la resolución|m
vertical resolution|alto de la resolución|m
image quality|calidad de imagen|f
image|imagen|f
overall volume|volumen general|m
cut scene|cinemáticas|fp
cut scenes|cinemáticas|fp
sub surface scattering|piel realista|f
sub subtitles surface scattering|piel realista|f
subtitles surface scattering|piel realista|f
nvidia nvidia scaling|escalado de NVIDIA (NIS)|m
field of view on foot|campo de visión a pie|m
field of view in ship|campo de visión en la nave|m
field of view on foot first person|campo de visión a pie en primera persona|m
field of view in ship first person|campo de visión en la nave en primera persona|m
hdr paper white|brillo base del HDR|m
hdr maximum brightness|brillo máximo del HDR|m
hdr display output|HDR|m
hdr display output nits|brillo máximo del HDR en nits|m
display output|salida de imagen|f
output|salida|f
full screen display mode|modo de pantalla completa|m
display monitor|monitor|m
display screen|monitor|m
display index|número de monitor|m
display number|número de monitor|m
window size x|ancho de la ventana|m
window size y|alto de la ventana|m
window resolution x|ancho de la ventana|m
window resolution y|alto de la ventana|m
window resolution size x|ancho de la ventana|m
window resolution size y|alto de la ventana|m
black level|nivel de negro|m
dynamic range|rango dinámico|m
graphics api|DirectX o Vulkan|m
graphics rhi|DirectX o Vulkan|m
direct x 12|DirectX 12|m
direct x 11|DirectX 11|m
safe frame|margen de la pantalla|m
ultra wide|pantalla ultraancha|f
frame rate limit on battery|límite de FPS con batería|m
frame rate limit in menu|límite de FPS en los menús|m
frame rate limit when backgrounded|límite de FPS en segundo plano|m
fps in active|menos FPS sin la ventana activa|mp
inactive|menos uso sin la ventana activa|m
mute in background|silencio en segundo plano|m
force feedback|fuerza del mando o volante|f
voice over|voces|fp
push to talk|pulsar para hablar|m
head bobbing|balanceo de la cabeza|m
head bob|balanceo de la cabeza|m
texel|píxeles|mp
indirect shadow|sombras indirectas|fp
capsule ambient occlusion|sombras de contacto de personajes|fp
pre pass|paso previo|m
equip shadow|sombras del equipo|fp
plant swing|movimiento de las plantas|m
level of detail bias|ajuste del nivel de detalle|m
motion|movimiento|m
environment|entorno|m
home|inicio|m
console|consola|f
speed tree|árboles|mp
button|botones|mp
action|acciones|fp
click|clic|m
assist|ayuda|f
tracking|seguimiento|m
tracker|seguimiento|m
rotate|giro|m
rotation|rotación|f
reset|restablecimiento|m
change|cambio|m
slot|ranura|f
stats|estadísticas|fp
statistics|estadísticas|fp
warmup|preparación|f
warming|preparación|f
shader warmup|preparación de sombreadores|f
shader warming|preparación de sombreadores|f
precision|precisión|f
digits|números|mp
units|unidades|fp
replay|repeticiones|fp
story|historia|f
online|juego en línea|m
friends|amigos|mp
round time|tiempo de cada ronda|m
rounds|rondas|fp
tournament|torneo|m
hardware|hardware|m
low pass|filtro de graves|m
steam|Steam|m
wind|viento|m
rain|lluvia|f
sun|sol|m
moon|luna|f
star|estrellas|fp
stars|estrellas|fp
actor fade|desvanecimiento de personajes|m
block|bloques|mp
grid|cuadrícula|f
map texture|texturas del mapa|fp
picture|imagen|f
scanlines|líneas de pantalla antigua|fp
boost|refuerzo|m
aggressiveness|intensidad|f
requirements warnings|avisos de requisitos|mp
warnings|avisos|mp
locale|idioma|m
glyph|iconos|mp
slow hdd|modo disco duro lento|m
cloud save|guardado en la nube|m
low spec mode|modo para PC modesto|m
on screen|en pantalla|f
quality|calidad|f
ambient occlusion|sombras de contacto (AO)|fp
anti aliasing|suavizado de bordes|m
field of view|campo de visión|m
depth of field|fondo desenfocado|m
level of detail|nivel de detalle|m
vertical sync|sincronización vertical|f
frame rate|FPS|mp
frame rate limit|límite de FPS|m
frame limit|límite de FPS|m
fps limit|límite de FPS|m
fps cap|límite de FPS|m
maximum fps|límite de FPS|m
maximum frame rate|límite de FPS|m
target fps|FPS buscados|mp
fps|FPS|mp
sound effects|efectos de sonido|mp
screen space reflections|reflejos en pantalla|mp
screen space reflection|reflejos en pantalla|mp
global illumination|iluminación global|f
subsurface scattering|piel realista|f
ray tracing|trazado de rayos|m
ray tracing path tracing|trazado de caminos|m
path tracing|trazado de caminos|m
frame generation|generación de fotogramas|f
multi frame generation|generación múltiple de fotogramas|f
anti lag|reducción de retraso (Anti-Lag)|f
motion blur|desenfoque de movimiento|m
radial blur|desenfoque radial|m
full screen|pantalla completa|f
variable rate shading|sombreado variable (VRS)|m
variable shading rate|sombreado variable (VRS)|m
contact shadow|sombras de contacto|fp
contact shadows|sombras de contacto|fp
capsule shadow|sombras suaves de personajes|fp
cascaded shadows|sombras del sol|fp
shadow map|mapa de sombras|m
shadow|sombras|fp
shadows|sombras|fp
texture|texturas|fp
textures|texturas|fp
texture filtering|filtrado de texturas|m
texture filter|filtrado de texturas|m
texture streaming|carga de texturas|f
streaming|carga por partes|f
anisotropic filtering|filtrado anisotrópico|m
anisotropic|filtrado anisotrópico|m
trilinear filtering|filtrado trilineal|m
filtering|filtrado|m
filter|filtro|m
sampler|filtrado de texturas|m
lighting|iluminación|f
light|luces|fp
light shaft|rayos de luz|mp
light shafts|rayos de luz|mp
god ray|rayos de luz|mp
reflection|reflejos|mp
reflections|reflejos|mp
water reflection|reflejos del agua|mp
refraction|refracciones|fp
refractions|refracciones|fp
volumetric fog|niebla volumétrica|f
volumetric clouds|nubes volumétricas|fp
volumetrics|niebla y humo volumétricos|mp
volume fog|niebla volumétrica|f
volume rendering|niebla volumétrica|f
fog volumes|niebla volumétrica|f
fog|niebla|f
cloud|nubes|fp
clouds|nubes|fp
sky|cielo|m
snow|nieve|f
effect|efectos|mp
effects|efectos|mp
visual effects|efectos visuales|mp
visual|imagen|f
post process|efectos de cámara|mp
post processing|efectos de cámara|mp
post processing effects|efectos de cámara|mp
postprocess|efectos de cámara|mp
image space effects|efectos de cámara|mp
particle|partículas|fp
particles|partículas|fp
foliage|vegetación|f
plant|plantas|fp
grass|hierba|f
tree|árboles|mp
trees|árboles|mp
leaves|hojas|fp
fronds|ramas|fp
terrain|terreno|m
landscape|terreno|m
planet|planetas|mp
base|bases|fp
water|agua|f
decal|marcas en superficies|fp
decals|marcas en superficies|fp
geometry|geometría|f
mesh|detalle de los modelos|m
static mesh|detalle del escenario|m
skeletal mesh|detalle de los personajes|m
model|modelos|mp
shader|sombreadores|mp
shaders|sombreadores|mp
shading|materiales|mp
material|materiales|mp
materials|materiales|mp
tessellation|teselado|m
normal mapping|relieve de superficies|m
parallax|relieve de superficies|m
specular|brillo de las superficies|m
translucency|transparencias|fp
translucent|transparencias|fp
transparent buffer|transparencias|fp
distortion|distorsión|f
distortion water|distorsión del agua|f
lens distortion|distorsión de lente|f
lens flare|destellos de lente|mp
lens flares|destellos de lente|mp
film grain|grano de película|m
chromatic aberration|aberración cromática|f
vignette|viñeteado|m
vignetting|viñeteado|m
vignette and scanlines|viñeteado y líneas|m
bloom|resplandor|m
blur|desenfoque|m
mirror|espejos|mp
crowd|gente|f
audience|público|m
skin|piel|f
eye|ojos|mp
face|caras|fp
hair|pelo|m
clothing|ropa|f
physics|físicas|fp
destruction|destrucción|f
blood|sangre|f
weather|clima|m
animation|animaciones|fp
detail|detalle|m
distance|distancia|f
draw distance|distancia de dibujado|f
view distance|distancia de visión|f
visibility|visibilidad|f
fade|desvanecimiento|m
fade distance|distancia de desvanecimiento|f
culling|ocultado|m
cull|ocultado|m
occlusion|ocultado|m
occlusion culling|no dibujar lo que no se ve|m
resolution|resolución|f
resolution scale|escala de resolución|f
resolution scaling|escala de resolución|f
render scale|escala de resolución|f
screen percentage|escala de resolución|f
image quality rate|escala de resolución|f
dynamic resolution|resolución dinámica|f
dynamic resolution scaling|resolución dinámica|f
resolution size x|ancho de la resolución|m
resolution size y|alto de la resolución|m
resolution x|ancho de la resolución|m
resolution y|alto de la resolución|m
resolution width|ancho de la resolución|m
resolution height|alto de la resolución|m
width|ancho|m
height|alto|m
size|tamaño|m
scale|escala|f
scaling|escalado|m
ratio|proporción|f
aspect ratio|proporción de la pantalla|f
aspect|proporción de la pantalla|f
safe zone|margen de la pantalla|m
screen|pantalla|f
full screen mode|modo de pantalla|m
window mode|modo de pantalla|m
screen mode|modo de pantalla|m
window type|modo de pantalla|m
window|ventana|f
borderless|ventana sin bordes|f
display|pantalla|f
monitor|monitor|m
desktop|escritorio|m
refresh rate|frecuencia de la pantalla|f
refresh|frecuencia de la pantalla|f
rate|ritmo|m
frequency|frecuencia|f
hdr|HDR|m
nits|nits|mp
luminance|luminosidad|f
paper white|brillo base del HDR|m
peak brightness|brillo máximo del HDR|m
brightness|brillo|m
contrast|contraste|m
gamma|gamma|f
gamut|gama de color|f
saturation|saturación|f
color|color|m
color space|espacio de color|m
exposure|exposición|f
tonemap|mapa de tonos|m
sharpness|nitidez|f
sharpening|nitidez|f
sharpen|nitidez|f
upscale|escalado de imagen|m
upscaler|escalado de imagen|m
upscaling|escalado de imagen|m
dlss|DLSS|m
dlaa|DLAA|m
fsr|FSR|m
fsr 1|FSR 1|m
fsr 2|FSR 2|m
fsr 3|FSR 3|m
fsr 4|FSR 4|m
ffxsr|FSR|m
amd fsr|FSR|m
amd|AMD|m
nvidia|NVIDIA|f
intel|Intel|m
nvidia dlss|DLSS|m
intel xess|XeSS|m
xess|XeSS|m
xell|XeLL|m
metal fx|MetalFX|m
nvidia scaling|escalado de NVIDIA (NIS)|m
reflex|NVIDIA Reflex|m
nvidia reflex|NVIDIA Reflex|m
low latency|baja latencia|f
latency|latencia|f
taa|TAA|m
temporal aa|TAA|m
fxaa|FXAA|m
mlaa|MLAA|m
smaa|SMAA|m
msaa|MSAA|m
ssaa|SSAA|m
cas|nitidez CAS|f
sli|SLI|m
stereo|3D estereoscópico|m
triple buffer|triple búfer|m
buffer|búfer|m
buffering|búfer|m
vk|Vulkan|m
vulkan|Vulkan|m
graphics|gráficos|mp
graphics quality|calidad de los gráficos|f
quality preset|calidad general|f
quality level|nivel de calidad|m
graphics preset|calidad general|f
performance|rendimiento|m
power saving|ahorro de energía|m
energy saving|ahorro de energía|m
video memory|memoria de la gráfica|f
memory|memoria|f
processor|procesador|m
graphics card|tarjeta gráfica|f
thread|hilos|mp
threads|hilos|mp
job|hilos de trabajo|mp
hdd|disco duro|m
cache|caché|f
volume|volumen|m
master volume|volumen general|m
music|música|f
voice|voces|fp
voice chat|chat de voz|m
dialogue|diálogos|mp
sound|sonido|m
audio|sonido|m
ambience|ambiente|m
combat|combate|m
battle|combate|m
ui|interfaz|f
interface|interfaz|f
radio|radio|f
headphone|auriculares|mp
headphones|auriculares|mp
speaker|altavoces|mp
reverb|eco|m
chat|chat|m
narration|narración|f
camera|cámara|f
camera shake|temblor de la cámara|m
camera shaking|temblor de la cámara|m
mouse|ratón|m
mouse wheel|rueda del ratón|f
keyboard|teclado|m
gamepad|mando|m
pad|mando|m
controller|mando|m
controls|controles|mp
control|control|m
joystick|palanca|f
stick|palanca|f
trigger|gatillos|mp
triggers|gatillos|mp
touch|pantalla táctil|f
gyro|giroscopio|m
input|entrada|f
sensitivity|sensibilidad|f
acceleration|aceleración|f
deceleration|frenado|m
speed|velocidad|f
dead zone|zona muerta|f
vibration|vibración|f
aim|puntería|f
aim assist|ayuda al apuntar|f
aim assistance|ayuda al apuntar|f
look|mirada|f
turn|giro|m
turning|giro|m
steering|dirección del vehículo|f
vehicle|vehículo|m
car|coche|m
ship|nave|f
on foot|a pie|m
lock on|fijar objetivo|m
target|objetivo|m
first person|primera persona|f
third person|tercera persona|f
response|respuesta|f
response curve|curva de respuesta|f
movement|movimiento|m
movements|movimientos|mp
crouch|agacharse|m
sprint|correr|m
jump|salto|m
hud|interfaz (HUD)|f
subtitles|subtítulos|mp
subtitle|subtítulos|mp
text|texto|m
texts|textos|mp
font|letra|f
language|idioma|m
crosshair|mira|f
crosshairs|mira|f
map|mapa|m
minimap|minimapa|m
compass|brújula|f
hint|pistas|fp
hints|pistas|fp
tutorials|tutoriales|mp
tutorial|tutorial|m
tips|consejos|mp
quest|misiones|fp
quest markers|marcas de misión|fp
markers|marcas|fp
indicator|indicador|m
damage|daño|m
damage numbers|números de daño|mp
damage indicator|indicador de daño|m
menu|menú|m
menus|menús|mp
theme|tema|m
cursor|cursor|m
ammo counter|contador de munición|m
healthbar|barra de vida|f
health|vida|f
stamina|resistencia|f
opacity|opacidad|f
background|fondo|m
title|título|m
nickname|apodo|m
names|nombres|mp
difficulty|dificultad|f
save|guardado|m
autosave|guardado automático|m
cinematic|cinemáticas|fp
cinematics|cinemáticas|fp
movie|vídeos|mp
intro|introducción|f
photo|fotos|fp
photo mode|modo foto|m
screenshot|capturas|fp
screen shot|capturas|fp
region|región|f
crossplay|juego cruzado|m
network|red|f
notification|avisos|mp
notifications|avisos|mp
accessibility|accesibilidad|f
color blind|daltonismo|m
nudity|desnudos|mp
censor|censura|f
streamer mode|modo streamer|m
game|juego|m
player|jugador|m
enemy|enemigos|mp
party|grupo|m
other|otros|mp
self|uno mismo|m
character|personajes|mp
characters|personajes|mp
npc|personajes del juego|mp
actor|personajes|mp
actors|personajes|mp
object|objetos|mp
objects|objetos|mp
item|objetos|mp
items|objetos|mp
weapon|armas|fp
world|mundo|m
scene|escena|f
city|ciudad|f
building|edificios|mp
zombie|zombis|mp
fps counter|contador de FPS|m
mode|modo|m
type|tipo|m
style|estilo|m
level|nivel|m
number|cantidad|f
count|cantidad|f
amount|cantidad|f
density|densidad|f
range|alcance|m
radius|radio|m
strength|fuerza|f
intensity|intensidad|f
power|potencia|f
multiplier|multiplicador|m
factor|factor|m
bias|ajuste fino|m
offset|desplazamiento|m
threshold|umbral|m
angle|ángulo|m
time|tiempo|m
delay|retraso|m
interval|intervalo|m
timer|temporizador|m
limit|límite|m
value|valor|m
index|número|m
percentage|porcentaje|m
start|inicio|m
end|fin|m
step|paso|m
splits|divisiones|fp
split screen|pantalla dividida|f
vertical split screen|pantalla dividida en vertical|f
correction|corrección|f
calibration|calibración|f
profile|perfil|m
preset|ajuste general|m
layout|distribución|f
adjust|ajuste|m
update|actualización|f
frames|fotogramas|mp
frame|fotogramas|mp
space|espacio|m
area|zona|f
zone|zona|f
edge|bordes|mp
center|centro|m
axis|eje|m
width height|tamaño|m
color red|rojo|m
megabytes|MB|mp
pause|pausa|f
focus|ventana activa|f
energy|energía|f
rendering|dibujado|m
render|dibujado|m
culture|idioma|m
confirm|confirmación|f
sway|balanceo|m
cull distance|distancia de ocultado|f
load distance|distancia de carga|f
pool|reserva|f
pixel|píxeles|mp
softness|suavidad|f
blend|mezcla|f
transition|transición|f
penumbra|borde suave|m
cascade|tramos|mp
cascades|tramos|mp
samples|muestras|fp
multi sample|suavizado de bordes (MSAA)|m
multi samples|suavizado de bordes (MSAA)|m
shutter speed|velocidad de obturación|f
zoom|zoom|m
laser|láser|m
exhaust|llamas del motor|fp
engine exhaust|llamas del motor|fp
filter quality|calidad del filtrado|f
variable frame rate|FPS variables|mp
inversion|inversión|f`;

/** Van detrás del nombre al que acompañan: inglés|español. */
const ADJECTIVES = `minimum|mínimo
maximum|máximo
horizontal|horizontal
vertical|vertical
x|horizontal
y|vertical
left|izquierdo
right|derecho
remote|remoto
mobile|móvil
indirect|indirecto
last|último
recommended|recomendado
cached|guardado
additional|adicional
persistent|permanente
quick|rápido
composite|combinado
deferred|diferido
dynamic|dinámico
static|fijo
high|alto
low|bajo
soft|suave
hard|duro
fast|rápido
large|grande
big|grande
small|pequeño
near|cercano
far|lejano
distant|lejano
local|local
global|general
directional|direccional
advanced|avanzado
automatic|automático
auto|automático
adaptive|adaptable
default|normal
custom|a medida
fixed|fijo
variable|variable
ambient|ambiental
secondary|secundario
primary|principal
main|principal
master|general
inner|interior
outer|exterior
enhanced|mejorado
extra|extra
realistic|realista
temporal|temporal
volumetric|volumétrico
tiled|por bloques
selected|elegido
preferred|preferido
aggressive|agresivo
modern|moderno
classic|clásico
alt|alternativo
lowest|más bajo
highest|más alto
interior|interior
exterior|exterior
initial|inicial
double|doble
single|único
half|a media resolución
linear|lineal
always|siempre
only|solo`;

/** Delante de todo: dicen qué hace la opción al encenderla. Vacío: no aporta nada. */
export const VERBS: Record<string, string> = { enable: "", enabled: "", use: "", using: "", used: "", allow: "", is: "", has: "", do: "", active: "", on: "", toggle: "", show: "Mostrar", hide: "Ocultar", disable: "Desactivar", disabled: "Desactivar", no: "Sin", invert: "Invertir", inverted: "Invertir", inversed: "Invertir", reverse: "Invertir", mute: "Silenciar", skip: "Saltar", force: "Forzar", lock: "Bloquear", keep: "Mantener" };
/** No cambian el sentido y estorban al traducir. */
export const SKIP = new Set(["option", "setting", "settings", "the", "of", "in", "for", "to", "and", "at", "with", "per", "a", "when", "by", "from", "should", "be", "based", "override", "current", "system", "r", "g", "v", "m", "cl", "con", "sg", "s", "d", "dx", "gameplay", "feature", "state", "set", "data", "process", "processing", "technique", "method", "info", "config", "user", "pc", "flag", "has", "ope", "operation"]);

export type Word = { es: string; kind: "m" | "f" | "mp" | "fp" | "a" };
export const WORDS: Map<string, Word> = new Map([
  ...ADJECTIVES.split("\n").map((l) => l.split("|")).map(([en, es]): [string, Word] => [en, { es, kind: "a" }]),
  ...NOUNS.split("\n").map((l) => l.split("|")).map(([en, es, kind]): [string, Word] => [en, { es, kind: kind as Word["kind"] }]),
]);

/** Valores escritos con palabras, sin espacios ni guiones. */
export const VALUES: Record<string, string> = Object.fromEntries(
  `low=Bajo;verylow=Muy bajo;lowest=Lo más bajo;medium=Medio;normal=Normal;standard=Estándar;high=Alto;veryhigh=Muy alto;highest=Lo más alto;ultra=Ultra;max=Máximo;maximum=Máximo;full=Completo;epic=Épico;off=Apagado;on=Encendido;none=Ninguno;auto=Automático;default=El normal del juego
custom=A medida;manual=A mano;balanced=Equilibrado;quality=Calidad;performance=Rendimiento;ultraperformance=Máximo rendimiento;ultraquality=Máxima calidad;borderless=Ventana sin bordes;windowed=Ventana;window=Ventana;fullscreen=Pantalla completa;windowedfullscreen=Ventana sin bordes;nolimit=Sin límite;unlimited=Sin límite
enabled=Encendido;disabled=Apagado;enabledboost=Encendido + Boost;easy=Fácil;hard=Difícil;veryhard=Muy difícil;story=Historia;never=Nunca;always=Siempre;unset=Sin elegir;notset=Sin elegir;unknown=Desconocido;headphones=Auriculares;variable=Variable;moderate=Moderado;enhanced=Mejorado;recommended=Recomendado;everything=Todo
spanish=Español;english=Inglés;horizontal=Horizontal;vertical=Vertical;insane=Demencial;psycho=Psicópata;fast=Rápido;slow=Lento;homecinema=Cine en casa;tvspeakers=Altavoces de la tele;smallspeakers=Altavoces pequeños;every5minutes=Cada 5 minutos;every10minutes=Cada 10 minutos;every30minutes=Cada 30 minutos`
    .split(/[;\n]/)
    .map((x) => x.split("=") as [string, string]),
);

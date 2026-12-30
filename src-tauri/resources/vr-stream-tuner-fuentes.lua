-- Streamer Tuner Tool: tiempo real de dibujo de cada fuente, con el medidor que OBS trae dentro
-- (el mismo que usa el complemento Source Profiler). Solo mide mientras la app lo pide; no cambia
-- nada en OBS ni se conecta a internet.
local obs = obslua
local ffi = require("ffi")

ffi.cdef([[
typedef struct obs_source obs_source_t;
typedef struct {
  uint64_t tick_avg, tick_max;
  uint64_t render_avg, render_max, render_gpu_avg, render_gpu_max;
  uint64_t render_sum, render_gpu_sum;
  double async_input, async_rendered;
  uint64_t async_input_best, async_input_worst, async_rendered_best, async_rendered_worst;
} vst_result_t;
typedef bool (*vst_enum_t)(void *, obs_source_t *);
void source_profiler_enable(bool enable);
void source_profiler_gpu_enable(bool enable);
bool source_profiler_fill_result(obs_source_t *source, vst_result_t *result);
void obs_enum_all_sources(vst_enum_t cb, void *param);
const char *obs_source_get_name(const obs_source_t *source);
const char *obs_source_get_id(const obs_source_t *source);
int obs_source_get_type(const obs_source_t *source);
bool obs_source_active(const obs_source_t *source);
bool obs_source_showing(const obs_source_t *source);
bool obs_source_enabled(const obs_source_t *source);
uint32_t obs_source_get_output_flags(const obs_source_t *source);
const char *obs_source_get_uuid(const obs_source_t *source);
obs_source_t *obs_filter_get_parent(const obs_source_t *filter);
obs_source_t *obs_filter_get_target(const obs_source_t *filter);
uint64_t obs_get_frame_interval_ns(void);
]])

local C = ffi.load("obs")
local DIR = script_path()
local ASK, OUT = DIR .. "pedir.txt", DIR .. "fuentes.json"
local KINDS = { [0] = "input", "filter", "transition", "scene" }
local measuring = false
local rows = {}
local result, below = ffi.new("vst_result_t"), ffi.new("vst_result_t")
local ASYNC_VIDEO = 5

local function text(p)
  if p == nil then return '""' end
  local s = ffi.string(p):gsub('[%c"\\]', function(c) return string.format("\\u%04x", c:byte()) end)
  return '"' .. s .. '"'
end

-- El tiempo de un filtro incluye lo que dibuja por debajo: se resta para dejar solo el suyo.
local function own(filter)
  local cpu, gpu = tonumber(result.render_sum), tonumber(result.render_gpu_sum)
  if bit.band(C.obs_source_get_output_flags(filter), ASYNC_VIDEO) == ASYNC_VIDEO then return cpu, gpu end
  local target = C.obs_filter_get_target(filter)
  while target ~= nil and not C.obs_source_enabled(target) do target = C.obs_filter_get_target(target) end
  if target == nil or not C.source_profiler_fill_result(target, below) then return cpu, gpu end
  return math.max(0, cpu - tonumber(below.render_sum)), math.max(0, gpu - tonumber(below.render_gpu_sum))
end

-- Lua no debe lanzar errores dentro de una llamada que viene de C.
local function add(source)
  if not C.source_profiler_fill_result(source, result) then return end
  local kind = KINDS[C.obs_source_get_type(source)]
  if not kind then return end
  local parent = nil
  if kind == "filter" then
    parent = C.obs_filter_get_parent(source)
    if parent == nil or not C.obs_source_enabled(source) then return end
  end
  local shown = parent or source
  local cpu, gpu = tonumber(result.render_sum), tonumber(result.render_gpu_sum)
  local once = tonumber(result.render_avg)
  local times = once > 0 and cpu / once or 0
  if parent then cpu, gpu = own(source) end
  rows[#rows + 1] = string.format(
    '{"uid":%s,"name":%s,"id":%s,"kind":"%s","parent":%s,"active":%s,"showing":%s,"tick":%.0f,"cpu":%.0f,"gpu":%.0f,"times":%.2f}',
    text(C.obs_source_get_uuid(source)), text(C.obs_source_get_name(source)), text(C.obs_source_get_id(source)), kind,
    parent and text(C.obs_source_get_uuid(parent)) or "null",
    tostring(C.obs_source_active(shown)), tostring(C.obs_source_showing(shown)),
    tonumber(result.tick_avg), cpu, gpu, times)
end

local callback = ffi.cast("vst_enum_t", function(_, source)
  pcall(add, source)
  return true
end)

local function enumerate() C.obs_enum_all_sources(callback, nil) end
jit.off(enumerate)

local function enable(on)
  if measuring == on then return end
  measuring = on
  C.source_profiler_enable(on)
  C.source_profiler_gpu_enable(on)
end

-- La app escribe la hora en `pedir.txt` mientras quiere datos.
local function wanted()
  local f = io.open(ASK, "r")
  if not f then return false end
  local t = tonumber(f:read("*l") or "")
  f:close()
  return t ~= nil and math.abs(os.time() - t) <= 10
end

local function step()
  local want = wanted()
  if want and measuring then
    rows = {}
    enumerate()
    local f = io.open(OUT, "w")
    if f then
      f:write(string.format('{"time":%d,"frame_ns":%.0f,"sources":[%s]}',
        os.time(), tonumber(C.obs_get_frame_interval_ns()), table.concat(rows, ",")))
      f:close()
    end
  end
  enable(want)
end

function script_description()
  return "Streamer Tuner Tool: mide cuánto tarda OBS en dibujar cada fuente.\nSolo mide mientras lo pides en la app.\n\nMeasures how long OBS takes to draw each source, only while you ask for it in the app."
end

function script_load(_) obs.timer_add(step, 1000) end

function script_unload() enable(false) end

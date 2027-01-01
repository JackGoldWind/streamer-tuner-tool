// Un mod de mentira con la misma forma que los de Reloaded-II. De aquí sale Ejemplo.dll, que usan las pruebas:
// dotnet build -c Release -o salida
using System.ComponentModel;
using System.ComponentModel.DataAnnotations;
using System.Text.Json.Serialization;

namespace Ejemplo;

public interface IConfiguratorV2 { }
public class Configurator : IConfiguratorV2
{
    public object[] Make(string dir) => new object[]
    {
        Configurable<Config>.FromFile(System.IO.Path.Combine(dir, "Config.json"), "General"),
        Configurable<Second>.FromFile(System.IO.Path.Combine(dir, "Segundo.json"), "Otra página"),
    };
}
public class Configurable<T> where T : Configurable<T>, new()
{
    [Browsable(false)] public string? FilePath { get; set; }
    public static T FromFile(string path, string name) => new T { FilePath = path + name };
}
public class SliderControlParamsAttribute : System.Attribute
{
    public SliderControlParamsAttribute(double minimum = 0, double maximum = 1, int ticks = 10) { }
}
public enum Level { [Display(Name = "Nada de nada")] None = -1, Low = 4, High = 9 }

public class Config : Configurable<Config>
{
    [Category("Música"), DisplayName("Más música"), Description("Añade temas.\nVarios."), DefaultValue(false)]
    public bool Music { get; set; } = true;
    public Level Level { get; set; } = Level.High;
    [DefaultValue(Level.Low)] public Level Marked { get; set; } = (Level)System.Math.Min(4, System.Environment.TickCount | 4);
    public byte Red { get; set; } = 200;
    public int Big { get; set; } = 70000;
    [SliderControlParams(0.5, 2.0)] public float Scale { get; set; } = 1.25f;
    public double Exact { get; set; } = 0.1;
    public string Text { get; set; } = "ñandú";
    public string Empty { get; set; } = "";
    [JsonPropertyName("otro_nombre")] public int Renamed { get; set; }
    [Display(Order = 0, Name = "El primero")] public int First { get; init; } = 7;
    public Inner Group { get; set; } = new();
    [JsonIgnore] public int Ignored { get; set; } = 1;
    [Browsable(false)] public int Hidden { get; set; } = 1;
    public int Computed => 3;
    [Description("This is a string.")] public string Template { get; set; } = "x";
    public int[] List { get; set; } = new int[0];
}
public class Inner { public bool IntroSkip { get; set; } }
public class Second : Configurable<Second> { public long Long { get; set; } = 5; }

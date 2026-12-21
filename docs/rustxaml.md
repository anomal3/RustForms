# RustXaml

Окна на Rust с разметкой XAML: синтаксис, стили и привязки как в WPF и WinUI 3. Работает рядом
с RustForms и от него не зависит.

| Тёмная тема и Mica | Светлая тема |
|---|---|
| ![Тёмная тема](xaml-dark.png) | ![Светлая тема](xaml-light.png) |

## Начало

В RustRover: **New Project → RustXaml**. Из командной строки:

```
rustxaml-preview project my-app
cd my-app
cargo run
```

Окно — это два файла. Разметка `main_window.xaml`:

```xml
<Window x:Class="MainWindow" x:DataType="MainViewModel" Title="Привет" Width="480" Height="320"
        xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
  <StackPanel Margin="24" Spacing="12">
    <TextBlock Text="{Binding Greeting}" Style="{StaticResource TitleTextBlockStyle}"/>
    <TextBox x:Name="NameBox" Text="{Binding Name}"/>
    <Button Content="Сохранить" Style="{StaticResource AccentButtonStyle}" Click="save_click"/>
  </StackPanel>
</Window>
```

Код `main_window.rs`:

```rust
use rustxaml::prelude::*;

#[derive(Default, ViewModel)]
pub struct MainViewModel {
    greeting: String,
    name: String,
}

#[xaml("main_window.xaml")]
pub struct MainWindow {
    vm: MainViewModel,
}

impl MainWindow {
    fn save_click(&mut self, _e: &RoutedArgs) {
        self.vm.greeting = format!("Привет, {}!", self.vm.name); // экран обновится сам
        self.name_box.set_text("");
    }
}
```

- `#[xaml]` добавляет поле для каждого `x:Name` (`NameBox` → `name_box`) и поле `window`.
- Поле `vm` — данные для привязок. Менять его можно обычным присваиванием, уведомления не нужны.
- Опечатка в теге, свойстве, имени обработчика или поле модели — ошибка сборки со строкой
  `.xaml`.

## Привязки

| Запись | Что делает |
|---|---|
| `{Binding User.Name}` | Поле модели; у полей ввода — в обе стороны |
| `{Binding Tasks[0].Title}` | Элемент списка |
| `{Binding Age, Mode=OneWay}` | `OneWay`, `TwoWay`, `OneTime` |
| `{Binding !IsBusy}` | Отрицание |
| `{Binding Price, StringFormat='{}{0:N2} ₽'}` | `F1`, `N0`, `P0`, `D3` |
| `{Binding Value, ElementName=Slider}`, `{Binding #Slider.Value}` | Свойство другого элемента |
| `{Binding Tag, RelativeSource={RelativeSource AncestorType=ListBox}}` | Также `Self`, `TemplatedParent` |
| `{Binding Page, Converter=Equals, ConverterParameter=1}` | Также `Not`, `IsNull`, `IsNotNull`, `ToUpper`, `ToLower`; свои — `App::converter` |
| `{Binding Name, UpdateSourceTrigger=LostFocus}` | Записать, когда поле потеряет фокус |

`Visibility` принимает и `bool`. Если введённое не подходит полю модели (буквы вместо числа),
модель не меняется, а у `TextBox` включается `HasError`.

Команды и вычисляемые поля:

```rust
#[commands]
impl TodoModel {
    fn add(&mut self) { … }                      // Command="{Binding Add}"
    fn can_add(&self) -> bool { … }              // доступна ли команда
    fn remove(&mut self, index: usize) { … }     // внутри строки списка номер придёт сам
    #[computed]
    fn total(&self) -> usize { self.tasks.len() } // {Binding Total}
}
```

## Что поддерживается

**Панели:** `Grid` (`Auto`, `*`, `2*`, пиксели, промежутки), `StackPanel`, `DockPanel`,
`WrapPanel`, `Canvas`, `Border`, `ScrollViewer`.

**Контролы:** `TextBlock`, `Button`, `RepeatButton`, `ToggleButton`, `HyperlinkButton`,
`TextBox`, `PasswordBox`, `CheckBox`, `RadioButton`, `ToggleSwitch`, `Slider`, `ProgressBar`,
`ProgressRing`, `ComboBox`, `ListBox`, `ItemsControl`, `Image` (PNG и JPEG), `ToolTip`, `Popup`,
`Rectangle`, `Ellipse`, `Path`. Длинные списки создают только видимые строки.

**Оформление:** `Style` с `BasedOn`, неявные стили, `ControlTemplate`, `DataTemplate`, `Trigger`,
`MultiTrigger`, `DataTrigger`, `ResourceDictionary` с `MergedDictionaries` и
`ThemeDictionaries`, градиенты, тени (`BoxShadow="0 8 16 #40000000"`), преобразования
(`RenderTransform="rotate(5) scale(1.1)"`), плавные переходы:

```xml
<Border.Transitions>
  <BrushTransition Property="Background" Duration="0:0:0.1"/>
</Border.Transitions>
```

Имена цветов и стилей темы — как в WinUI 3: `AccentButtonStyle`, `TitleTextBlockStyle`,
`CardBackgroundFillColorDefaultBrush`, `TextFillColorSecondaryBrush`. Акцентный цвет в Windows
берётся из системы. Тему меняет `self.window.set_theme(Theme::Dark)`, фон Windows 11 включает
`SystemBackdrop="Mica"`.

Общие стили программы: `App::new().resources(resources!("app.xaml")).run(MainWindow::load())`.

## Чем отличается от WPF

- Это подмножество: готовый файл WPF без правок может не открыться. Неизвестное — всегда ошибка.
- `x:Name` внутри шаблона не становится полем структуры.
- Триггеры шаблона важнее значений из `Style`, как в WinUI: свой `Background` у кнопки при
  наведении сменится цветом темы, если не задать свой `Template`.
- `Storyboard`, `Run`, `RichTextBox`, `DataGrid`, `TreeView`, `Menu`, `TabControl` пока нет.
- Полупрозрачная группа: `Opacity` умножается на каждый элемент внутри, а не на готовую картинку.

## Свой контрол

`card.xaml` и `card.rs` рядом с окном:

```xml
<UserControl x:Class="Card" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
  <x:Members><x:Property Name="Title" Type="Text" Default="Без имени"/></x:Members>
  <Border Style="{StaticResource CardStyle}">
    <TextBlock Text="{TemplateBinding Title}"/>
  </Border>
</UserControl>
```

```rust
#[xaml("card.xaml")]
#[derive(Default)]
pub struct Card {}
```

В окне: `xmlns:local="using:crate::card"` и `<local:Card Title="{Binding Name}"/>`.

## Окно из кода

| Вызов | Что делает |
|---|---|
| `self.window.message_box(…)`, `confirm`, `open_file`, `save_file` | Системные диалоги |
| `self.window.show(Other::load())` | Ещё одно окно |
| `self.window.show_dialog(Other::load(), \|me: &mut MainWindow, dialog, ok\| …)` | Диалог; согласие — `self.window.accept()` |
| `self.window.every(Duration::from_millis(30), \|me: &mut MainWindow\| …)` | Таймер; `after` — один раз |
| `self.window.dispatcher().post(\|me: &mut MainWindow\| …)` | Работа из другого потока |

## Живой просмотр

В RustRover файл `.xaml` открывается рядом с картинкой окна: она обновляется при наборе, щелчок
находит тег, двойной щелчок создаёт обработчик. Данные для просмотра — в файле
`main_window.design.json`. Запущенная отладочная программа сама подхватывает сохранённый
`.xaml`, данные модели при этом остаются.

Без IDE: `rustxaml-preview render main_window.xaml снимок.png --dark --scale 2`.

## Отрисовка

Рисует видеокарта (Direct3D 12, Vulkan, Metal), а без неё — процессор, картинка та же.
Переменная среды `RUSTXAML_RENDERER=cpu` или `gpu` выбирает вручную. Программа только с
процессорной отрисовкой меньше:

```toml
rustxaml = { …, default-features = false }
```

//! Компоновка, стили, шаблоны, триггеры и контролы на коротких кусках разметки.

use rustxaml::{
    Backend, Bindable, Data, Element, Host, Key, Modifiers, Seg, ViewModel,
    preview::{Preview, PreviewOptions, preview},
};

fn show(text: &str) -> Preview {
    show_with(text, PreviewOptions { dark: Some(false), ..Default::default() })
}

fn show_with(text: &str, options: PreviewOptions) -> Preview {
    let window = if text.trim_start().starts_with("<Window") {
        text.to_owned()
    } else {
        format!("<Window Width=\"400\" Height=\"300\">{text}</Window>")
    };
    match preview("w.xaml", move |p| (p == "w.xaml").then(|| window.clone()), options) {
        Ok(p) => p,
        Err(errors) => panic!("{}", errors.iter().map(|e| format!("{e}\n")).collect::<String>()),
    }
}

/// x, y, ширина, высота в окне.
fn place(host: &Host, name: &str) -> (f32, f32, f32, f32) {
    let e = host.element(name);
    assert!(e.exists(), "нет элемента {name}");
    let at = e.window_position();
    (at.x, at.y, e.width(), e.height())
}

fn click(host: &mut Host, name: &str) {
    let (x, y, w, h) = place(host, name);
    host.click(x + w / 2.0, y + h / 2.0);
}

fn shot(host: &mut Host, name: &str) {
    if let Ok(dir) = std::env::var("RUSTXAML_SNAPSHOT") {
        std::fs::write(format!("{dir}/{name}.png"), host.render(Backend::Cpu).to_png()).unwrap();
    }
}

fn color(e: &Element, name: &str) -> (u8, u8, u8) {
    let c = e.color(name).unwrap_or_else(|| panic!("{name} не цвет"));
    (c.r, c.g, c.b)
}

// ---- компоновка ----

#[test]
fn grid_mixes_auto_star_and_pixels() {
    let p = show(
        r#"<Grid ColumnDefinitions="Auto,*,2*,50" RowDefinitions="40,*" ColumnSpacing="10">
  <Border x:Name="a" Width="30"/>
  <Border x:Name="b" Grid.Column="1"/>
  <Border x:Name="c" Grid.Column="2" Margin="5"/>
  <Border x:Name="d" Grid.Column="3"/>
  <Border x:Name="e" Grid.Row="1" Grid.Column="1" Grid.ColumnSpan="2"/>
</Grid>"#,
    );
    let h = &p.host;
    // 400 − 30 − 50 − 3 промежутка по 10 = 290 на три доли.
    assert_eq!(place(h, "a"), (0.0, 0.0, 30.0, 40.0));
    let b = place(h, "b");
    assert!((b.0 - 40.0).abs() < 1.0 && (b.2 - 96.67).abs() < 1.0, "{b:?}");
    let c = place(h, "c");
    assert!((c.2 - 183.3).abs() < 1.0 && c.1 == 5.0 && c.3 == 30.0, "{c:?}");
    assert_eq!(place(h, "d").0, 350.0);
    let e = place(h, "e");
    assert!((e.2 - 300.0).abs() < 1.0 && e.1 == 40.0 && e.3 == 260.0, "{e:?}");
}

#[test]
fn nested_grids_with_content_sizes() {
    let p = show(
        r#"<Grid x:Name="outer" HorizontalAlignment="Left" VerticalAlignment="Top" ColumnDefinitions="Auto,*">
  <Grid x:Name="inner" ColumnDefinitions="*,*" RowDefinitions="Auto,Auto">
    <Border x:Name="a" Width="40" Height="20"/>
    <Border Grid.Column="1" Width="60" Height="30"/>
    <Border Grid.Row="1" Height="10"/>
  </Grid>
  <Border x:Name="b" Grid.Column="1" Width="25"/>
</Grid>"#,
    );
    // Равные доли подбираются под самое широкое содержимое.
    assert_eq!(place(&p.host, "inner").2, 120.0);
    assert_eq!(place(&p.host, "outer"), (0.0, 0.0, 145.0, 40.0));
    assert_eq!(place(&p.host, "a").0, 10.0);
}

#[test]
fn margins_alignment_and_limits() {
    let p = show(
        r#"<Grid>
  <Border x:Name="a" Margin="10,20,30,40"/>
  <Border x:Name="b" Width="100" Height="50" HorizontalAlignment="Right" VerticalAlignment="Bottom" Margin="0,0,5,6"/>
  <Border x:Name="c" MaxWidth="200" MinHeight="400"/>
  <Border x:Name="d" Width="80" HorizontalAlignment="Center" VerticalAlignment="Top" Height="10"/>
  <Border x:Name="gone" Visibility="Collapsed" Width="50"/>
</Grid>"#,
    );
    let h = &p.host;
    assert_eq!(place(h, "a"), (10.0, 20.0, 360.0, 240.0));
    assert_eq!(place(h, "b"), (295.0, 244.0, 100.0, 50.0));
    assert_eq!(place(h, "c"), (100.0, 0.0, 200.0, 400.0));
    assert_eq!(place(h, "d"), (160.0, 0.0, 80.0, 10.0));
    assert_eq!(place(h, "gone").2, 0.0);
}

#[test]
fn stack_dock_wrap_and_canvas() {
    let p = show(
        r#"<DockPanel>
  <Border x:Name="top" DockPanel.Dock="Top" Height="30"/>
  <StackPanel x:Name="side" DockPanel.Dock="Left" Width="100" Spacing="5">
    <Border x:Name="s1" Height="10"/><Border Height="99" Visibility="Collapsed"/><Border x:Name="s2" Height="10"/>
  </StackPanel>
  <WrapPanel x:Name="wrap" DockPanel.Dock="Bottom" Orientation="Horizontal" Spacing="10">
    <Border x:Name="w1" Width="200" Height="20"/><Border x:Name="w2" Width="80" Height="10"/><Border x:Name="w3" Width="80" Height="10"/>
  </WrapPanel>
  <Canvas><Border x:Name="free" Canvas.Right="10" Canvas.Top="7" Width="20" Height="20"/></Canvas>
</DockPanel>"#,
    );
    let h = &p.host;
    assert_eq!(place(h, "top"), (0.0, 0.0, 400.0, 30.0));
    assert_eq!(place(h, "s2"), (0.0, 45.0, 100.0, 10.0));
    // 20 + 10 + 10 = 40 — две строки и промежуток.
    assert_eq!(place(h, "wrap"), (100.0, 260.0, 300.0, 40.0));
    assert_eq!(place(h, "w2").0, 310.0);
    assert_eq!((place(h, "w3").0, place(h, "w3").1), (100.0, 290.0));
    assert_eq!((place(h, "free").0, place(h, "free").1), (370.0, 37.0));
}

#[test]
fn text_wraps_and_pushes_the_next_element() {
    let p = show(
        r#"<StackPanel Width="120" HorizontalAlignment="Left">
  <TextBlock x:Name="long" TextWrapping="Wrap" Text="Довольно длинная строка, которая не помещается"/>
  <Border x:Name="next" Height="10"/>
</StackPanel>"#,
    );
    let long = place(&p.host, "long");
    assert!(long.3 >= 60.0 && long.2 <= 120.0, "{long:?}");
    assert_eq!(place(&p.host, "next").1, long.3);
}

#[test]
fn scrolling_reaches_the_end_and_focus_follows() {
    let mut p = show(
        r#"<ScrollViewer x:Name="scroll">
  <StackPanel><Border Height="500"/><Button x:Name="far" Content="Далеко"/></StackPanel>
</ScrollViewer>"#,
    );
    let h = &mut p.host;
    assert!(place(h, "far").1 >= 500.0);
    h.mouse_move(50.0, 50.0);
    h.wheel(-3.0);
    assert!((place(h, "far").1 - 452.0).abs() < 1.0);
    h.wheel(-100.0);
    let far = place(h, "far");
    assert!((far.1 + far.3 - 300.0).abs() < 1.0, "{far:?}");
    h.wheel(100.0);
    // Tab прокручивает к элементу сам.
    h.key_down(Some(Key::Tab), "Tab");
    let far = place(h, "far");
    assert!(far.1 + far.3 <= 300.5, "{far:?}");
    shot(h, "scroll");
}

// ---- стили, шаблоны, триггеры, переходы ----

#[test]
fn styles_inherit_and_local_values_win() {
    let p = show(
        r##"<StackPanel>
  <StackPanel.Resources>
    <Style TargetType="TextBlock"><Setter Property="FontSize" Value="20"/></Style>
    <Style x:Key="Base" TargetType="Button"><Setter Property="Width" Value="90"/><Setter Property="Height" Value="50"/></Style>
    <Style x:Key="Big" TargetType="Button" BasedOn="{StaticResource Base}"><Setter Property="Width" Value="150"/></Style>
  </StackPanel.Resources>
  <TextBlock x:Name="t" Text="x"/>
  <Button x:Name="a" Style="{StaticResource Big}"/>
  <Button x:Name="b" Style="{StaticResource Big}" Width="33"/>
</StackPanel>"##,
    );
    assert_eq!(p.host.element("t").get("FontSize").shown(), "20");
    assert_eq!((place(&p.host, "a").2, place(&p.host, "a").3), (150.0, 50.0));
    assert_eq!(place(&p.host, "b").2, 33.0);
}

#[test]
fn a_button_can_look_completely_different_without_rust() {
    let mut p = show(
        r##"<Grid>
  <Grid.Resources>
    <Style TargetType="Button">
      <Setter Property="Template"><Setter.Value>
        <ControlTemplate TargetType="Button">
          <Grid Width="120" Height="120">
            <Ellipse x:Name="Disk" Fill="#FF8000" Stroke="#803000" StrokeThickness="4"/>
            <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/>
          </Grid>
          <ControlTemplate.Triggers>
            <Trigger Property="IsPointerOver" Value="True"><Setter TargetName="Disk" Property="Fill" Value="#FFC000"/></Trigger>
            <MultiTrigger>
              <Condition Property="IsPointerOver" Value="True"/><Condition Property="IsPressed" Value="True"/>
              <Setter TargetName="Disk" Property="Fill" Value="#FF0000"/>
            </MultiTrigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value></Setter>
    </Style>
  </Grid.Resources>
  <Button x:Name="round" Content="Диск" Click="hit" HorizontalAlignment="Center"/>
</Grid>"##,
    );
    let h = &mut p.host;
    let center = |h: &mut Host| {
        let b = h.render(Backend::Cpu);
        let q = b.pixel(200, 110);
        (q[0], q[1], q[2])
    };
    assert_eq!(center(h), (255, 128, 0));
    h.mouse_move(200.0, 150.0);
    assert_eq!(center(h), (255, 192, 0));
    h.mouse_down();
    assert_eq!(center(h), (255, 0, 0));
    shot(h, "round");
    h.mouse_up();
    h.mouse_move(5.0, 5.0);
    assert_eq!(center(h), (255, 128, 0));
    assert_eq!(p.calls(), ["hit"]);
}

#[test]
fn transitions_move_smoothly() {
    let mut p = show(
        r##"<Border x:Name="b" Background="#000000" Opacity="1">
  <Border.Transitions>
    <BrushTransition Property="Background" Duration="0:0:1"/><DoubleTransition Property="Opacity" Duration="0:0:0.5"/>
  </Border.Transitions>
</Border>"##,
    );
    let h = &mut p.host;
    h.tick(10.0);
    let b = h.element("b");
    b.set_background(rustxaml::Color::rgb(200, 100, 0));
    assert_eq!(color(&b, "Background"), (0, 0, 0));
    assert!(h.tick(10.25));
    let mid = color(&b, "Background");
    assert!(mid.0 > 20 && mid.0 < 199, "{mid:?}");
    assert!(!h.tick(11.1));
    assert_eq!(color(&b, "Background"), (200, 100, 0));
}

#[test]
fn themes_switch_without_reloading() {
    let mut p = show(
        r##"<Window Width="200" Height="100" RequestedTheme="Light">
  <Window.Resources><ResourceDictionary>
    <ResourceDictionary.ThemeDictionaries>
      <ResourceDictionary x:Key="Light"><SolidColorBrush x:Key="Mine" Color="#112233"/></ResourceDictionary>
      <ResourceDictionary x:Key="Dark"><SolidColorBrush x:Key="Mine" Color="#AABBCC"/></ResourceDictionary>
    </ResourceDictionary.ThemeDictionaries>
  </ResourceDictionary></Window.Resources>
  <Border x:Name="b" Background="{DynamicResource Mine}"/>
</Window>"##,
    );
    assert_eq!(color(&p.host.element("b"), "Background"), (0x11, 0x22, 0x33));
    let window = p.host.element("b").parent().unwrap();
    window.set("RequestedTheme", rustxaml::Value::Enum(2));
    p.host.tick(1.0);
    assert_eq!(color(&p.host.element("b"), "Background"), (0xAA, 0xBB, 0xCC));
    assert_eq!(color(&window, "Background"), (0x20, 0x20, 0x20));
}

// ---- контролы ----

#[test]
fn radio_buttons_slider_switch_and_progress() {
    let mut p = show(
        r#"<StackPanel Margin="10" Spacing="6">
  <StackPanel><RadioButton x:Name="r1" Content="1" IsChecked="True"/><RadioButton x:Name="r2" Content="2"/></StackPanel>
  <Slider x:Name="s" Maximum="10" Value="2" ValueChanged="moved"/>
  <ProgressBar x:Name="bar" Maximum="10" Value="{Binding Value, ElementName=s}"/>
  <TextBlock x:Name="label" Text="{Binding #s.Value, StringFormat='{0:F1}'}"/>
  <ToggleSwitch x:Name="t" Toggled="switched"/>
  <ProgressRing IsIndeterminate="False" Value="65"/>
</StackPanel>"#,
    );
    let h = &mut p.host;
    click(h, "r2");
    assert!(!h.element("r1").get("IsChecked").is_on() && h.element("r2").get("IsChecked").is_on());
    let s = place(h, "s");
    h.click(s.0 + s.2 - 10.0, s.1 + 16.0);
    assert_eq!(h.element("s").get("Value").shown(), "10");
    h.key_down(Some(Key::Left), "ArrowLeft");
    assert_eq!(h.element("bar").get("Value").shown(), "9");
    assert_eq!(h.element("label").get("Text").shown(), "9.0");
    let t = place(h, "t");
    h.click(t.0 + 20.0, t.1 + 16.0);
    assert!(h.element("t").get("IsOn").is_on());
    h.tick(1.0);
    h.mouse_move(390.0, 290.0);
    h.tick(3.0);
    shot(h, "controls-light");
    assert_eq!(p.calls(), ["moved", "moved", "switched"]);
}

#[test]
fn combo_box_opens_selects_and_closes() {
    let mut p = show(
        r#"<StackPanel Margin="10"><ComboBox x:Name="c" Width="150" PlaceholderText="Выберите" SelectionChanged="chosen">
  <x:String>Красный</x:String><x:String>Зелёный</x:String><ComboBoxItem Content="Синий"/>
</ComboBox></StackPanel>"#,
    );
    let h = &mut p.host;
    click(h, "c");
    assert!(h.element("c").get("IsDropDownOpen").is_on());
    shot(h, "combo");
    let c = place(h, "c");
    // Вторая строка списка под полем.
    h.click(c.0 + 40.0, c.1 + c.3 + 62.0);
    assert_eq!(h.element("c").get("SelectedIndex").shown(), "1");
    assert!(!h.element("c").get("IsDropDownOpen").is_on());
    assert!(h.element("c").shown_text().contains("Зелёный"));
    h.key_down(Some(Key::Down), "ArrowDown");
    assert_eq!(h.element("c").get("SelectedIndex").shown(), "2");
    // Щелчок мимо закрывает, но ничего не нажимает.
    click(h, "c");
    h.click(390.0, 290.0);
    assert!(!h.element("c").get("IsDropDownOpen").is_on());
    assert_eq!(p.calls(), ["chosen", "chosen"]);
}

#[test]
fn text_box_edits_selects_and_undoes() {
    let mut p = show(
        r#"<StackPanel Margin="10" Spacing="8">
  <TextBox x:Name="t" Header="Имя" MaxLength="12" PlaceholderText="Введите"/>
  <TextBox x:Name="m" AcceptsReturn="True" TextWrapping="Wrap" Height="80" Text="раз два"/>
  <PasswordBox x:Name="pw" Password="секрет"/>
</StackPanel>"#,
    );
    let h = &mut p.host;
    let ctrl = Modifiers { shift: false, command: true };
    let shift = Modifiers { shift: true, command: false };
    let text = |h: &Host, n: &str| h.element(n).get("Text").shown();
    let t = place(h, "t");
    h.click(t.0 + 50.0, t.1 + t.3 - 12.0);
    h.text_input("привет");
    h.text_input(" мир");
    assert_eq!(text(h, "t"), "привет мир");
    h.text_input("12345");
    assert_eq!(text(h, "t"), "привет мир12");
    h.set_modifiers(ctrl);
    h.key_down(None, "Z");
    assert_eq!(text(h, "t"), "");
    h.key_down(None, "Y");
    assert_eq!(text(h, "t"), "привет мир12");
    h.key_down(Some(Key::Backspace), "Backspace");
    assert_eq!(text(h, "t"), "привет ");
    h.set_modifiers(shift);
    h.key_down(Some(Key::Home), "Home");
    h.set_modifiers(ctrl);
    h.key_down(Some(Key::Cut), "X");
    assert_eq!(text(h, "t"), "");
    h.key_down(Some(Key::Paste), "V");
    h.key_down(Some(Key::Paste), "V");
    assert_eq!(text(h, "t"), "привет приве");
    h.set_modifiers(Modifiers::default());

    let m = place(h, "m");
    h.click(m.0 + m.2 - 20.0, m.1 + 15.0);
    h.key_down(Some(Key::Enter), "Enter");
    h.text_input("три");
    assert_eq!(text(h, "m"), "раз два\nтри");
    h.key_down(Some(Key::Up), "ArrowUp");
    h.text_input("!");
    assert_eq!(text(h, "m"), "раз! два\nтри");
    // Незаконченный ввод китайского виден, но в текст не попадает.
    h.preedit("ni");
    assert_eq!(text(h, "m"), "раз! два\nтри");
    h.preedit("");
    shot(h, "text");

    // Пароль не показывается и не копируется.
    assert!(!h.element("pw").shown_text().contains("секрет"));
    click(h, "pw");
    h.set_modifiers(ctrl);
    h.key_down(Some(Key::SelectAll), "A");
    h.key_down(Some(Key::Copy), "C");
    h.set_modifiers(Modifiers::default());
    click(h, "t");
    h.set_modifiers(ctrl);
    h.key_down(Some(Key::SelectAll), "A");
    h.key_down(Some(Key::Paste), "V");
    assert!(!text(h, "t").contains("секрет"));
}

#[test]
fn tooltip_appears_after_a_pause() {
    let mut p = show(r#"<Button x:Name="b" Content="?" ToolTip="Подсказка"/>"#);
    let h = &mut p.host;
    let b = place(h, "b");
    h.mouse_move(b.0 + 5.0, b.1 + 5.0);
    h.tick(0.3);
    let before = h.render(Backend::Cpu);
    h.tick(1.0);
    let after = h.render(Backend::Cpu);
    assert!(before != after);
    shot(h, "tooltip");
    h.mouse_move(390.0, 290.0);
    assert!(h.render(Backend::Cpu) != after);
}

#[test]
fn events_bubble_and_can_be_followed() {
    let mut p = show(
        r#"<Border Background="White" PreviewMouseDown="first" PointerPressed="outer" KeyDown="key">
  <Border x:Name="inner" Width="50" Height="50" Background="Red" MouseDown="inner_down" Tapped="tap" MouseEnter="enter"/>
</Border>"#,
    );
    click(&mut p.host, "inner");
    assert_eq!(p.calls(), ["enter", "first", "inner_down", "outer", "tap"]);
}

#[derive(Default, ViewModel)]
struct Item {
    name: String,
    done: bool,
}

#[derive(Default, ViewModel)]
struct Items {
    list: Vec<Item>,
    chosen: i32,
    hidden: bool,
}

#[test]
fn data_triggers_panels_and_visibility() {
    let model = Items {
        list: (0..5).map(|i| Item { name: format!("№{i}"), done: i % 2 == 1 }).collect(),
        chosen: 1,
        hidden: true,
    };
    let options = PreviewOptions { model: Some(Box::new(model)), dark: Some(false), ..Default::default() };
    let mut p = show_with(
        r#"<StackPanel>
  <ItemsControl x:Name="tiles" ItemsSource="{Binding List}">
    <ItemsControl.ItemsPanel><ItemsPanelTemplate><WrapPanel Orientation="Horizontal"/></ItemsPanelTemplate></ItemsControl.ItemsPanel>
    <ItemsControl.ItemTemplate><DataTemplate>
      <Border x:Name="Tile" Width="100" Height="40" Background="Silver"><TextBlock Text="{Binding Name}"/></Border>
      <DataTemplate.Triggers><DataTrigger Binding="{Binding Done}" Value="True"><Setter TargetName="Tile" Property="Background" Value="Lime"/></DataTrigger></DataTemplate.Triggers>
    </DataTemplate></ItemsControl.ItemTemplate>
  </ItemsControl>
  <ListBox x:Name="names" ItemsSource="{Binding List}" DisplayMemberPath="Name" SelectedIndex="{Binding Chosen}" Height="100"/>
  <Border x:Name="no" Height="20" Visibility="{Binding !Hidden}"/>
</StackPanel>"#,
        options,
    );
    let h = &mut p.host;
    assert_eq!(h.warnings(), Vec::<String>::new());
    let shotp = h.render(Backend::Cpu);
    assert_eq!(shotp.pixel(90, 35)[..3], [0xC0, 0xC0, 0xC0]);
    assert_eq!(shotp.pixel(190, 35)[..3], [0, 255, 0]);
    // 4 плитки в первой строке, пятая во второй.
    assert_eq!(place(h, "tiles").3, 80.0);
    assert!(h.element("names").shown_text().starts_with("№0 №1"));
    assert!(!h.element("no").is_visible());
    let n = place(h, "names");
    h.click(n.0 + 50.0, n.1 + 22.0);
    assert_eq!(h.element("names").get("SelectedIndex").shown(), "0");
    shot(h, "lists");
}

#[test]
fn broken_references_warn_instead_of_crashing() {
    let model = Items::default();
    let options = PreviewOptions { model: Some(Box::new(model)), ..Default::default() };
    let p = show_with(
        r#"<StackPanel><TextBlock Text="{Binding Value, ElementName=nobody}"/><Border Background="{StaticResource Nope}"/><Image Source="нет.png"/></StackPanel>"#,
        options,
    );
    assert_eq!(p.host.warnings().len(), 3, "{:?}", p.host.warnings());
    let _ = Items::default().get(&[Seg::Field("list".into())]) == Some(Data::List(0));
}

use rustxaml_markup::{
    Context, Expr, Object,
    document::{Condition, Key},
    schema::{Event, T, p},
    value::Literal,
};

fn errors(text: &str) -> Vec<String> {
    let mut context = Context::new(|_| None);
    context.parse("w.xaml", text);
    context.errors.iter().map(ToString::to_string).collect()
}

#[test]
fn window_from_the_plan_is_understood() {
    let text = r##"<Window x:Class="MainWindow" x:DataType="MainViewModel" Title="Привет" Width="480"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
  <StackPanel Margin="24" Spacing="12">
    <TextBlock Text="{Binding Greeting}" Style="{StaticResource TitleTextBlockStyle}"/>
    <TextBox x:Name="NameBox" Text="{Binding Name, Mode=TwoWay}"/>
    <Button Content="Сохранить" Click="save_click" Grid.Row="2"/>
    <Button Command="{Binding AddItem}">Ещё</Button>
  </StackPanel>
</Window>"##;
    let mut context = Context::new(|_| None);
    let document = context.parse("w.xaml", text).unwrap();
    assert_eq!(context.errors, []);
    assert_eq!(document.class.as_deref(), Some("MainWindow"));
    assert_eq!(document.names[0].name, "NameBox");
    assert_eq!((document.names[0].ty, document.handlers[0].event), (T::TextBox, Event::Click));
    let checks: Vec<_> = document.checks.iter().map(|c| (c.field.as_str(), c.command)).collect();
    assert_eq!(checks, [("greeting", false), ("name", false), ("add_item", true)]);
    let Some(Expr::Object(Object::Element(panel))) =
        document.root.sets.iter().find(|s| s.prop == p::Content).map(|s| &s.value)
    else {
        panic!()
    };
    let Some(Expr::Children(items)) = panel.sets.last().map(|s| &s.value) else { panic!() };
    assert_eq!(items.len(), 4);
    assert_eq!(items[3].sets[1].value, Expr::Literal(Literal::Text("Ещё".into())));
}

#[test]
fn mistakes_are_explained_with_their_place() {
    assert_eq!(errors("<Buton/>"), ["w.xaml:1:2: неизвестный элемент `Buton`; может быть, `Button`?"]);
    assert_eq!(errors("<Button Contant='x'/>"), ["w.xaml:1:9: у `Button` нет свойства `Contant`; может быть, `Content`?"]);
    assert_eq!(errors("<Button Width='wide'/>"), ["w.xaml:1:16: `wide` — не число и не Auto"]);
    assert_eq!(
        errors("<Button HorizontalAlignment='Middle'/>"),
        ["w.xaml:1:30: `Middle` не подходит, можно: Left, Center, Right, Stretch"]
    );
    assert_eq!(
        errors("<Border>\n<Button/>\n<Button/>\n</Border>"),
        ["w.xaml:3:2: в `Border` помещается один элемент; оберните в <StackPanel> или <Grid>"]
    );
    // Одна ошибка не мешает увидеть остальные.
    assert_eq!(errors("<Grid><Buton/><Button Click='1'/><Border Widht='1'/></Grid>").len(), 3);
    assert_eq!(errors("<Grid x:Name='A'><Button Name='a'/></Grid>"), ["w.xaml:1:32: имя `a` уже занято"]);
    assert_eq!(errors("<Control/>"), ["w.xaml:1:2: `Control` — общий предок, тегом его не пишут"]);
}

#[test]
fn styles_templates_and_triggers() {
    let text = r##"<ResourceDictionary>
  <ResourceDictionary.ThemeDictionaries>
    <ResourceDictionary x:Key="Light"><SolidColorBrush x:Key="Fill" Color="White" Opacity="0.5"/></ResourceDictionary>
    <ResourceDictionary x:Key="Dark"><SolidColorBrush x:Key="Fill" Color="{StaticResource Accent}"/></ResourceDictionary>
  </ResourceDictionary.ThemeDictionaries>
  <Style TargetType="Button">
    <Setter Property="Padding" Value="8,4"/>
    <Setter Property="Template">
      <Setter.Value>
        <ControlTemplate>
          <Border x:Name="Root" Background="{TemplateBinding Background}">
            <Border.Transitions><BrushTransition Property="Background" Duration="0:0:0.1"/></Border.Transitions>
            <ContentPresenter/>
          </Border>
          <ControlTemplate.Triggers>
            <Trigger Property="IsMouseOver" Value="True">
              <Setter TargetName="Root" Property="Background" Value="{DynamicResource Fill}"/>
            </Trigger>
          </ControlTemplate.Triggers>
        </ControlTemplate>
      </Setter.Value>
    </Setter>
  </Style>
</ResourceDictionary>"##;
    let mut context = Context::new(|_| None);
    let dictionary = context.parse("t.xaml", text).unwrap().dictionary().unwrap();
    assert_eq!(context.errors, []);
    assert!(dictionary.light.is_some() && dictionary.dark.is_some());
    let (Key::Type(T::Button), Object::Style(style), _) = &dictionary.entries[0] else { panic!() };
    let Expr::Object(Object::ControlTemplate(template)) = &style.setters[1].value else { panic!() };
    assert_eq!(template.target, T::Button);
    assert!(matches!(template.triggers[0].conditions[0], Condition::Property { prop: p::IsPointerOver, .. }));
    let bad = text.replace("TargetName=\"Root\"", "TargetName=\"Rot\"").replace("Property=\"Padding\"", "Property=\"Text\"");
    assert_eq!(errors(&bad).len(), 2);
}

#[test]
fn own_controls_come_from_their_files() {
    let card = r#"<UserControl x:Class="Card">
  <x:Members><x:Property Name="Title" Type="Text" Default="Без имени"/></x:Members>
  <TextBlock Text="{TemplateBinding Title}"/>
</UserControl>"#;
    let read = |path: &str| (path == "ui/card.xaml").then(|| card.to_owned());
    let mut context = Context::new(read);
    let text = r#"<Window xmlns:local="using:crate::card"><local:Card x:Name="First" Title="Да"/></Window>"#;
    let document = context.parse("ui/w.xaml", text).unwrap();
    assert_eq!(context.errors, []);
    assert_eq!(context.users[0].module, "crate::card");
    assert_eq!(document.names[0].user, Some(0));
    assert_eq!(context.custom[0].default, Literal::Text("Без имени".into()));
    context.parse("ui/x.xaml", &text.replace("Title=", "Titel="));
    assert_eq!(context.errors.len(), 1);
}

#[test]
fn circles_are_errors_not_crashes() {
    let read = |path: &str| {
        Some(match path {
            "a.xaml" => r#"<ResourceDictionary><ResourceDictionary.MergedDictionaries><ResourceDictionary Source="b.xaml"/></ResourceDictionary.MergedDictionaries></ResourceDictionary>"#,
            "b.xaml" => r#"<ResourceDictionary Source="a.xaml"/>"#,
            "card.xaml" => r#"<UserControl xmlns:l="using:x"><l:Card/></UserControl>"#,
            _ => return None,
        }.to_owned())
    };
    for file in ["a.xaml", "card.xaml"] {
        let mut context = Context::new(read);
        context.load(file);
        assert!(!context.errors.is_empty(), "{file}");
    }
}

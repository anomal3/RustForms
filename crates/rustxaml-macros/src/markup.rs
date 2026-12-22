use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use rustxaml_markup::{
    Context, Document,
    document::Named,
    schema::T,
    value::snake,
};
use syn::{Error, Fields, ItemStruct, LitStr};

/// Где искать файлы.
struct Place {
    /// Папка с `Cargo.toml`.
    manifest: PathBuf,
    /// Файл Rust, в котором написан макрос.
    source: Option<PathBuf>,
}

impl Place {
    fn new() -> Self {
        let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
        // Путь бывает относительным — от корня рабочего пространства.
        let source = proc_macro::Span::call_site().local_file().and_then(|file| {
            if file.is_absolute() {
                return Some(file);
            }
            manifest.ancestors().map(|dir| dir.join(&file)).find(|p| p.is_file())
        });
        Self { manifest, source }
    }

    /// Путь файла разметки от папки проекта, через `/`.
    fn resolve(&self, path: &LitStr) -> Result<String, Error> {
        let beside = self.source.as_ref().and_then(|s| s.parent()).map(|d| d.join(path.value()));
        let candidates = [
            beside.clone(),
            Some(self.manifest.join("src").join(path.value())),
            Some(self.manifest.join(path.value())),
        ];
        let Some(found) = candidates.into_iter().flatten().find(|p| p.is_file()) else {
            let wanted = beside.unwrap_or_else(|| self.manifest.join("src").join(path.value()));
            return Err(Error::new(path.span(), format!("нет файла {}", wanted.display())));
        };
        let relative = found.strip_prefix(&self.manifest).unwrap_or(&found);
        Ok(relative.to_string_lossy().replace('\\', "/"))
    }
}

struct Loaded {
    context: Context<'static>,
    document: Option<std::rc::Rc<Document>>,
    /// Прочитанные файлы.
    files: Vec<String>,
    errors: Vec<Error>,
}

fn load(place: &Place, path: &str, span: Span) -> Loaded {
    let files = std::rc::Rc::new(RefCell::new(Vec::<String>::new()));
    let (seen, root) = (files.clone(), place.manifest.clone());
    let mut context = Context::new(move |path: &str| {
        let text = std::fs::read_to_string(root.join(path)).ok()?;
        if !seen.borrow().iter().any(|f| f == path) {
            seen.borrow_mut().push(path.to_owned());
        }
        Some(text)
    });
    let document = context.load(path);
    let mut errors: Vec<Error> =
        context.errors.iter().map(|e| Error::new(span, e.to_string())).collect();
    for (asset, file, pos) in &context.assets {
        if !place.manifest.join(asset).is_file() {
            let message = format!("{file}:{}:{}: нет картинки {asset}", pos.line, pos.column);
            errors.push(Error::new(span, message));
        }
    }
    let files = files.borrow().clone();
    Loaded { context, document, files, errors }
}

/// Выражение `Source` со всеми файлами внутри программы.
fn source(place: &Place, path: &str, loaded: &Loaded) -> TokenStream {
    let absolute = |p: &str| place.manifest.join(p).to_string_lossy().into_owned();
    let files = loaded.files.iter().map(|f| {
        let full = absolute(f);
        quote!((#f, ::core::include_str!(#full)))
    });
    let mut assets: Vec<&String> = loaded.context.assets.iter().map(|a| &a.0).collect();
    assets.sort();
    assets.dedup();
    let assets = assets.into_iter().filter(|a| Path::new(&absolute(a)).is_file()).map(|a| {
        let full = absolute(a);
        quote!((#a, ::core::include_bytes!(#full)))
    });
    let folder = place.manifest.to_string_lossy();
    quote! {
        ::rustxaml::Source {
            path: #path,
            files: &[#(#files),*],
            assets: &[#(#assets),*],
            folder: if ::core::cfg!(debug_assertions) {
                ::core::option::Option::Some(#folder)
            } else {
                ::core::option::Option::None
            },
        }
    }
}

pub fn resources(path: &LitStr) -> Result<TokenStream, Error> {
    let place = Place::new();
    let name = place.resolve(path)?;
    let loaded = load(&place, &name, path.span());
    if let Some(error) = combine(loaded.errors.clone()) {
        return Err(error);
    }
    Ok(source(&place, &name, &loaded))
}

fn combine(errors: Vec<Error>) -> Option<Error> {
    errors.into_iter().reduce(|mut all, e| {
        all.combine(e);
        all
    })
}

/// Тип ручки для именованного элемента.
fn handle(named: &Named) -> TokenStream {
    let name = match named.ty {
        T::TextBlock => "TextBlock",
        T::TextBox => "TextBox",
        T::PasswordBox => "PasswordBox",
        T::ToggleSwitch => "ToggleSwitch",
        T::ScrollViewer => "ScrollViewer",
        T::Image => "Image",
        T::RichTextBox => "RichTextBox",
        T::WebView => "WebView",
        T::MediaElement => "MediaElement",
        T::MenuItem => "MenuItem",
        T::ContentDialog => "ContentDialog",
        T::Calendar | T::DatePicker => "DatePicker",
        T::NumberBox => "RangeBase",
        T::TreeView => "TreeView",
        T::DataGrid => "DataGrid",
        T::Menu | T::ContextMenu | T::TreeViewItem => "FrameworkElement",
        T::Window => "Window",
        ty if ty.is(T::ToggleButton) => "ToggleButton",
        ty if ty.is(T::ButtonBase) => "Button",
        ty if ty.is(T::RangeBase) => "RangeBase",
        ty if ty.is(T::ItemsControl) => "Selector",
        T::UserControl => "FrameworkElement",
        ty if ty.is(T::ContentControl) => "ContentControl",
        _ => "FrameworkElement",
    };
    let name = format_ident!("{name}");
    quote!(::rustxaml::#name)
}

/// Тип модели из `x:DataType`; `local:Task` ищется в модуле из `xmlns:local`.
fn data_type(name: &str) -> Option<syn::Path> {
    let name = name.rsplit_once(':').map_or(name, |(_, last)| last);
    syn::parse_str(&name.replace('.', "::")).ok()
}

pub fn window(path: &LitStr, mut item: ItemStruct) -> Result<TokenStream, Error> {
    let place = Place::new();
    let xaml = place.resolve(path)?;
    let mut loaded = load(&place, &xaml, path.span());
    let Some(document) = loaded.document.clone() else {
        return Err(combine(loaded.errors)
            .unwrap_or_else(|| Error::new(path.span(), format!("{xaml} не разобран"))));
    };
    let ident = item.ident.clone();
    let mut errors = std::mem::take(&mut loaded.errors);

    let is_window = document.root.ty == T::Window;
    if !is_window && document.root.ty != T::UserControl {
        errors.push(Error::new(path.span(), format!("{xaml}: корень — <Window> или <UserControl>")));
    }
    if let Some(class) = &document.class
        && ident != class
    {
        let message = format!("{xaml}: x:Class=\"{class}\", а структура называется {ident}");
        errors.push(Error::new(ident.span(), message));
    }
    if !item.generics.params.is_empty() {
        errors.push(Error::new_spanned(&item.generics, "у окна не бывает параметров типа"));
    }

    // Поля.
    if matches!(item.fields, Fields::Unit) {
        item.fields = Fields::Named(syn::parse_quote!({}));
        item.semi_token = None;
    }
    let Fields::Named(fields) = &mut item.fields else {
        return Err(Error::new_spanned(&item.fields, "нужна структура с именованными полями"));
    };
    let has_model = fields.named.iter().any(|f| f.ident.as_ref().is_some_and(|i| i == "vm"));
    let own_field =
        if is_window { format_ident!("window") } else { format_ident!("control") };
    let own_type =
        if is_window { quote!(::rustxaml::Window) } else { quote!(::rustxaml::FrameworkElement) };
    let mut added = vec![(own_field.clone(), own_type)];
    for named in &document.names {
        added.push((format_ident!("{}", snake(&named.name)), handle(named)));
    }
    for (name, ty) in &added {
        if fields.named.iter().any(|f| f.ident.as_ref() == Some(name)) {
            errors.push(Error::new(name.span(), format!("поле `{name}` уже занято: его создаёт {xaml}")));
            continue;
        }
        let doc = format!("Из {xaml}.");
        fields.named.push(syn::parse_quote!(#[doc = #doc] #[allow(dead_code)] pub #name: #ty));
    }
    let all: Vec<_> = fields.named.iter().filter_map(|f| f.ident.clone()).collect();

    // Обработчики: их наличие проверяется по тексту, чтобы назвать строку разметки.
    let text = place.source.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    let mut methods: Vec<&str> = Vec::new();
    for handler in &document.handlers {
        let method = &*handler.method;
        if methods.contains(&method) {
            continue;
        }
        let missing = text.as_ref().is_some_and(|t| {
            !t.match_indices("fn ").any(|(i, _)| {
                let rest = t[i + 3..].trim_start();
                rest.strip_prefix(method).is_some_and(|r| r.trim_start().starts_with('('))
            })
        });
        if missing {
            errors.push(Error::new(
                path.span(),
                format!(
                    "{xaml}:{}:{}: в {ident} нет метода `fn {method}(&mut self, e: &RoutedArgs)`",
                    handler.pos.line, handler.pos.column
                ),
            ));
            continue;
        }
        methods.push(method);
    }
    let calls = methods.iter().map(|m| {
        let name = format_ident!("{m}");
        quote!(#m => self.#name(e),)
    });

    // Привязки проверяются по типу модели.
    let root_type = document.data_type.as_deref().and_then(data_type);
    let checks = document.checks.iter().filter_map(|c| {
        let ty = data_type(&c.data_type)?;
        let field = &c.field;
        let what = if c.command { "команды" } else { "поля" };
        let message = format!(
            "{xaml}:{}:{}: в {} нет {what} `{field}`",
            c.pos.line, c.pos.column, c.data_type
        );
        let found = |ty: &syn::Path| {
            if c.command {
                quote!(::rustxaml::data::contains(<#ty>::__COMMANDS, #field))
            } else {
                quote! {
                    ::rustxaml::data::contains(<#ty as ::rustxaml::Described>::FIELDS, #field)
                        || ::rustxaml::data::contains(<#ty>::__COMPUTED, #field)
                }
            }
        };
        let mut condition = found(&ty);
        // Команда строки списка может быть у модели всего окна.
        if c.command && let Some(root) = &root_type {
            let outer = found(root);
            condition = quote!(#condition || #outer);
        }
        Some(quote! {
            const _: () = {
                #[allow(unused_imports)]
                use ::rustxaml::data::NoCommands as _;
                ::core::assert!(#condition, #message);
            };
        })
    });

    let children = document.used.iter().filter_map(|&i| {
        let user = &loaded.context.users[i];
        let name = &user.name;
        let path: syn::Path = syn::parse_str(&format!("{}::{name}", user.module)).ok()?;
        Some(quote!(#name => ::core::option::Option::Some(::std::boxed::Box::new(<#path>::create())),))
    });
    let attach = document.names.iter().map(|n| {
        let field = snake(&n.name);
        let ident = format_ident!("{field}");
        quote!(self.#ident = names.get(#field).into();)
    });
    let (model, model_mut) = if has_model {
        (quote!(::core::option::Option::Some(&self.vm)), quote!(::core::option::Option::Some(&mut self.vm)))
    } else {
        (quote!(::core::option::Option::None), quote!(::core::option::Option::None))
    };
    let source = source(&place, &xaml, &loaded);
    let entry = if is_window {
        quote! {
            impl #ident {
                /// Создаёт окно по разметке. Показывает его `App::run` или `window.show`.
                pub fn load() -> Self {
                    let mut window = Self::create();
                    let names = ::rustxaml::open(<Self as ::rustxaml::XamlWindow>::SOURCE);
                    ::rustxaml::Component::attach(&mut window, &names);
                    window
                }
            }

            impl ::rustxaml::XamlWindow for #ident {
                const SOURCE: ::rustxaml::Source = #source;

                fn window(&self) -> &::rustxaml::Window {
                    &self.window
                }
            }
        }
    } else {
        // Сборка должна заметить изменение разметки и у своего контрола.
        quote!(const _: ::rustxaml::Source = #source;)
    };
    let errors = errors.into_iter().map(Error::into_compile_error);

    Ok(quote! {
        #(#errors)*
        #item
        #(#checks)*

        impl #ident {
            #[doc(hidden)]
            pub fn create() -> Self {
                Self { #(#all: ::core::default::Default::default()),* }
            }
        }

        #entry

        impl ::rustxaml::Component for #ident {
            fn attach(&mut self, names: &::rustxaml::Names) {
                self.#own_field = names.root().into();
                #(#attach)*
            }

            #[allow(unused_variables)]
            fn event(&mut self, method: &str, e: &::rustxaml::RoutedArgs) {
                match method {
                    #(#calls)*
                    _ => {}
                }
            }

            fn model(&self) -> ::core::option::Option<&dyn ::rustxaml::Bindable> {
                #model
            }

            fn model_mut(&mut self) -> ::core::option::Option<&mut dyn ::rustxaml::Bindable> {
                #model_mut
            }

            fn child(
                &self,
                name: &str,
            ) -> ::core::option::Option<::std::boxed::Box<dyn ::rustxaml::Component>> {
                match name {
                    #(#children)*
                    _ => ::core::option::Option::None,
                }
            }

            fn as_any_mut(&mut self) -> &mut dyn ::core::any::Any {
                self
            }
        }
    })
}

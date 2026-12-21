use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Data, DeriveInput, Error, Fields, FnArg, ImplItem, ItemImpl, ReturnType, Type};

pub fn derive(input: &DeriveInput) -> Result<TokenStream, Error> {
    let name = &input.ident;
    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(&input.generics, "ViewModel не бывает с параметрами типа"));
    }
    match &input.data {
        Data::Struct(data) => structure(name, &data.fields),
        Data::Enum(data) => {
            let mut variants = Vec::new();
            for v in &data.variants {
                if !matches!(v.fields, Fields::Unit) {
                    return Err(Error::new_spanned(v, "привязывается только перечисление без данных"));
                }
                variants.push(&v.ident);
            }
            let names: Vec<String> = variants.iter().map(ToString::to_string).collect();
            Ok(quote! {
                impl ::rustxaml::FromData for #name {
                    fn from_data(data: &::rustxaml::Data) -> ::core::option::Option<Self> {
                        // Номер приходит от SelectedIndex.
                        if let ::rustxaml::Data::Number(n) = data {
                            return [#(Self::#variants),*].into_iter().nth(*n as usize);
                        }
                        let text = data.to_text();
                        #(if text.eq_ignore_ascii_case(#names) {
                            return ::core::option::Option::Some(Self::#variants);
                        })*
                        ::core::option::Option::None
                    }
                }

                impl ::rustxaml::Bindable for #name {
                    fn get(&self, path: &[::rustxaml::Seg]) -> ::core::option::Option<::rustxaml::Data> {
                        if !path.is_empty() {
                            return ::core::option::Option::None;
                        }
                        ::core::option::Option::Some(match self { #(Self::#variants => #names.into(),)* })
                    }

                    fn set(&mut self, path: &[::rustxaml::Seg], value: ::rustxaml::Data) -> bool {
                        match <Self as ::rustxaml::FromData>::from_data(&value) {
                            ::core::option::Option::Some(value) if path.is_empty() => {
                                *self = value;
                                true
                            }
                            _ => false,
                        }
                    }
                }
            })
        }
        Data::Union(_) => Err(Error::new_spanned(name, "ViewModel — это структура или перечисление")),
    }
}

fn structure(name: &syn::Ident, fields: &Fields) -> Result<TokenStream, Error> {
    let empty = syn::punctuated::Punctuated::new();
    let fields = match fields {
        Fields::Named(fields) => &fields.named,
        Fields::Unit => &empty,
        Fields::Unnamed(fields) => {
            return Err(Error::new_spanned(fields, "у полей модели должны быть имена"));
        }
    };
    let mut idents = Vec::new();
    for field in fields {
        let mut skip = false;
        for a in field.attrs.iter().filter(|a| a.path().is_ident("vm")) {
            a.parse_nested_meta(|meta| {
                if meta.path.is_ident("skip") {
                    skip = true;
                    Ok(())
                } else {
                    Err(meta.error("можно только #[vm(skip)]"))
                }
            })?;
        }
        if !skip {
            idents.extend(field.ident.clone());
        }
    }
    let names: Vec<String> =
        idents.iter().map(|i| i.to_string().trim_start_matches("r#").to_owned()).collect();
    Ok(quote! {
        impl ::rustxaml::Described for #name {
            const FIELDS: &'static [&'static str] = &[#(#names),*];
        }

        /// Структуру целиком из разметки не создать, меняются только её поля.
        impl ::rustxaml::FromData for #name {
            fn from_data(_: &::rustxaml::Data) -> ::core::option::Option<Self> {
                ::core::option::Option::None
            }
        }

        #[allow(unused_imports, unused_variables)]
        const _: () = {
            use ::core::option::Option::{None, Some};
            use ::rustxaml::{Bindable, Data, Seg, data::NoCommands as _};

            impl Bindable for #name {
                fn get(&self, path: &[Seg]) -> ::core::option::Option<Data> {
                    match path {
                        [] => Some(Data::Object),
                        [Seg::Field(name), rest @ ..] => match &**name {
                            #(#names => Bindable::get(&self.#idents, rest),)*
                            name if rest.is_empty() => self.__computed(name),
                            _ => None,
                        },
                        _ => None,
                    }
                }

                fn set(&mut self, path: &[Seg], value: Data) -> bool {
                    match path {
                        [Seg::Field(name), rest @ ..] => match &**name {
                            #(#names => Bindable::set(&mut self.#idents, rest, value),)*
                            _ => false,
                        },
                        _ => false,
                    }
                }

                fn call(&mut self, path: &[Seg], argument: &Data) -> bool {
                    match path {
                        [Seg::Field(name)] => self.__call(name, argument),
                        [Seg::Field(name), rest @ ..] => match &**name {
                            #(#names => Bindable::call(&mut self.#idents, rest, argument),)*
                            _ => false,
                        },
                        _ => false,
                    }
                }

                fn can(&self, path: &[Seg]) -> ::core::option::Option<bool> {
                    match path {
                        [Seg::Field(name)] => self.__can(name),
                        [Seg::Field(name), rest @ ..] => match &**name {
                            #(#names => Bindable::can(&self.#idents, rest),)*
                            _ => None,
                        },
                        _ => None,
                    }
                }
            }
        };
    })
}

pub fn commands(mut item: ItemImpl) -> Result<TokenStream, Error> {
    if let Some((_, path, _)) = &item.trait_ {
        return Err(Error::new_spanned(path, "#[commands] пишут над обычным impl, а не над трейтом"));
    }
    let ty = item.self_ty.clone();
    let mut guards = Vec::new();
    let mut found = Vec::new();
    let mut computed = Vec::new();
    for member in &mut item.items {
        let ImplItem::Fn(f) = member else { continue };
        let name = f.sig.ident.clone();
        let marked = f.attrs.iter().any(|a| a.path().is_ident("computed"));
        f.attrs.retain(|a| !a.path().is_ident("computed"));
        let Some(FnArg::Receiver(me)) = f.sig.inputs.first() else {
            if marked {
                return Err(Error::new_spanned(&f.sig, "#[computed] пишут над методом с &self"));
            }
            continue;
        };
        if me.reference.is_none() {
            continue;
        }
        if marked {
            if me.mutability.is_some() || f.sig.inputs.len() != 1 || matches!(f.sig.output, ReturnType::Default) {
                return Err(Error::new_spanned(&f.sig, "вычисляемое поле выглядит так: fn total(&self) -> i32"));
            }
            computed.push(name);
        } else if me.mutability.is_some() {
            let argument = match f.sig.inputs.iter().nth(1) {
                Some(FnArg::Typed(a)) => Some((*a.ty).clone()),
                _ => None,
            };
            if f.sig.inputs.len() <= 2 && f.sig.asyncness.is_none() {
                found.push((name, argument));
            }
        } else if name.to_string().starts_with("can_") && f.sig.inputs.len() == 1 {
            guards.push(name);
        }
    }
    let names: Vec<String> = found.iter().map(|(n, _)| n.to_string()).collect();
    let calls = found.iter().map(|(name, argument)| {
        let text = name.to_string();
        match argument {
            None => quote! { #text => { let _ = self.#name(); true } },
            Some(ty) => {
                // Строку удобнее принимать как &str.
                let (parsed, pass) = match ty {
                    Type::Reference(r) => {
                        let inner = &r.elem;
                        if quote!(#inner).to_string() == "str" {
                            (quote!(::std::string::String), quote!(&value))
                        } else {
                            (quote!(#inner), quote!(&value))
                        }
                    }
                    other => (quote!(#other), quote!(value)),
                };
                quote! {
                    #text => match <#parsed as ::rustxaml::FromData>::from_data(argument) {
                        ::core::option::Option::Some(value) => {
                            let _ = self.#name(#pass);
                            true
                        }
                        ::core::option::Option::None => false,
                    }
                }
            }
        }
    });
    let cans = found.iter().map(|(name, _)| {
        let text = name.to_string();
        let guard = format_ident!("can_{name}");
        if guards.contains(&guard) {
            quote!(#text => ::core::option::Option::Some(self.#guard()),)
        } else {
            quote!(#text => ::core::option::Option::Some(true),)
        }
    });
    let computed_names: Vec<String> = computed.iter().map(ToString::to_string).collect();
    let extra: ItemImpl = syn::parse_quote! {
        #[allow(non_upper_case_globals)]
        impl #ty {
            #[doc(hidden)]
            pub const __COMMANDS: &'static [&'static str] = &[#(#names),*];
            #[doc(hidden)]
            pub const __COMPUTED: &'static [&'static str] = &[#(#computed_names),*];

            #[doc(hidden)]
            #[allow(unused_variables)]
            pub fn __call(&mut self, name: &str, argument: &::rustxaml::Data) -> bool {
                match name {
                    #(#calls)*
                    _ => false,
                }
            }

            #[doc(hidden)]
            pub fn __can(&self, name: &str) -> ::core::option::Option<bool> {
                match name {
                    #(#cans)*
                    _ => ::core::option::Option::None,
                }
            }

            #[doc(hidden)]
            pub fn __computed(&self, name: &str) -> ::core::option::Option<::rustxaml::Data> {
                match name {
                    #(#computed_names => ::rustxaml::Bindable::get(&self.#computed(), &[]),)*
                    _ => ::core::option::Option::None,
                }
            }
        }
    };
    Ok(quote!(#item #extra))
}

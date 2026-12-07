use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::{
    Ident, ItemFn, ItemStruct, LitStr, Path, ReceiverKind, Token, parse_macro_input, parse_quote,
};

/// Implement the trait MessageName for the given struct.
/// Example:
/// #[message(message_name)]
#[proc_macro_attribute]
pub fn message(args: TokenStream, input: TokenStream) -> TokenStream {
    let message_name = parse_macro_input!(args with parse_message_name);
    let input_struct = parse_macro_input!(input as ItemStruct);
    let struct_name = &input_struct.ident;
    let message_trait: Path = match mediator_path() {
        Some(path) => parse_quote!(#path::MessageName),
        None => parse_quote!(MessageName),
    };

    quote! {
        #input_struct

        impl #message_trait for #struct_name {
            fn message_name(&self) -> &'static str {
                #message_name
            }

            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }
        }
    }
    .into()
}

#[proc_macro_attribute]
pub fn request_handler(args: TokenStream, input: TokenStream) -> TokenStream {
    let RequestHandlerArgs {
        handler,
        request_name,
        response_name,
    } = parse_macro_input!(args as RequestHandlerArgs);
    let function = parse_macro_input!(input as ItemFn);
    let signature = &function.sig;
    let method = &signature.ident;
    let visibility = &function.vis;

    let has_shared_receiver = signature
        .receiver()
        .is_some_and(|receiver| matches!(receiver.kind, ReceiverKind::Reference(_, _, None)));
    if !has_shared_receiver || signature.inputs.len() != 2 {
        return syn::Error::new_spanned(
            signature,
            "expected a function with &self and one request argument",
        )
        .into_compile_error()
        .into();
    }
    let Some(mediator) = mediator_path() else {
        return syn::Error::new_spanned(method, "request_handler requires the mediator crate")
            .into_compile_error()
            .into();
    };

    let handler_impl = if signature.asyncness.is_some() {
        quote! {
            impl #mediator::AsyncRequestHandler for #handler {
                fn handle_request_async(
                    &self,
                    request: ::std::sync::Arc<dyn #mediator::MessageName>,
                ) -> #mediator::RequestFuture<'_> {
                    ::std::boxed::Box::pin(#mediator::__handle_typed_request_async(
                        request, #request_name, #response_name, |request| Self::#method(self, request),
                    ))
                }
            }
        }
    } else {
        quote! {
            impl #mediator::RequestHandler for #handler {
                fn handle_request(
                    &self,
                    request: ::std::sync::Arc<dyn #mediator::MessageName>,
                ) -> ::std::result::Result<
                    ::std::sync::Arc<dyn #mediator::MessageName>,
                    ::std::string::String,
                > {
                    #mediator::__handle_typed_request(request, #request_name, #response_name, |request| {
                        Self::#method(self, request)
                    })
                }
            }
        }
    };

    quote! {
        #[#mediator::message(#request_name)]
        #visibility struct #handler {}

        impl #handler {
            #function
        }

        #handler_impl
    }
    .into()
}

fn mediator_path() -> Option<Path> {
    match crate_name("mediator").ok()? {
        FoundCrate::Itself => Some(parse_quote!(::mediator)),
        FoundCrate::Name(name) => {
            let name = format_ident!("r#{name}");
            Some(parse_quote!(::#name))
        }
    }
}

struct RequestHandlerArgs {
    handler: Ident,
    request_name: LitStr,
    response_name: LitStr,
}

impl Parse for RequestHandlerArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let handler = input.parse()?;
        input.parse::<Token![,]>()?;
        let request_name = parse_message_name(input)?;
        input.parse::<Token![,]>()?;
        let response_name = parse_message_name(input)?;
        if input.peek(Token![,]) {
            input.parse::<Token![,]>()?;
        }
        Ok(Self {
            handler,
            request_name,
            response_name,
        })
    }
}

fn parse_message_name(input: ParseStream<'_>) -> syn::Result<LitStr> {
    let lookahead = input.lookahead1();
    if lookahead.peek(LitStr) {
        input.parse()
    } else if lookahead.peek(Ident) {
        let name: Ident = input.parse()?;
        Ok(LitStr::new(&name.to_string(), name.span()))
    } else {
        Err(lookahead.error())
    }
}

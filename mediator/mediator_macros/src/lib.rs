use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::{
    Ident, ItemFn, ItemStruct, LitStr, Path, ReceiverKind, Token, parse_macro_input, parse_quote,
};

/// Implement the trait MessageName for the given struct.
/// Example:
/// #[message(message_name)]
#[proc_macro_attribute]
pub fn message(args: TokenStream, input: TokenStream) -> TokenStream {
    let input_struct = parse_macro_input!(input as ItemStruct);
    let struct_name = &input_struct.ident;
    let message_name = if args.is_empty() {
        LitStr::new(&struct_name.unraw().to_string(), struct_name.span())
    } else {
        parse_macro_input!(args with parse_message_name)
    };
    let message_trait: Path = match mediator_path() {
        Some(path) => parse_quote!(#path::MessageName),
        None => parse_quote!(MessageName),
    };
    let mut generics = input_struct.generics.clone();
    if !generics.params.is_empty() {
        generics.make_where_clause().predicates.push(parse_quote!(
            Self: ::std::marker::Send + ::std::marker::Sync + 'static
        ));
    }
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();

    quote! {
        #input_struct

        impl #impl_generics #message_trait for #struct_name #type_generics #where_clause {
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
    expand_handler(function, handler, request_name, Some(response_name))
}

#[proc_macro_attribute]
pub fn message_handler(args: TokenStream, input: TokenStream) -> TokenStream {
    let MessageHandlerArgs {
        handler,
        message_name,
    } = parse_macro_input!(args as MessageHandlerArgs);
    let function = parse_macro_input!(input as ItemFn);
    expand_handler(function, handler, message_name, None)
}

fn expand_handler(
    function: ItemFn,
    handler: Ident,
    message_name: LitStr,
    response_name: Option<LitStr>,
) -> TokenStream {
    let signature = &function.sig;
    let method = &signature.ident;
    let visibility = &function.vis;

    let has_shared_receiver = signature
        .receiver()
        .is_some_and(|receiver| matches!(receiver.kind, ReceiverKind::Reference(_, _, None)));
    if !has_shared_receiver || signature.inputs.len() != 2 {
        return syn::Error::new_spanned(
            signature,
            "expected a function with &self and one message argument",
        )
        .into_compile_error()
        .into();
    }
    let Some(mediator) = mediator_path() else {
        return syn::Error::new_spanned(method, "the handler macro requires the mediator crate")
            .into_compile_error()
            .into();
    };

    let is_async = signature.asyncness.is_some();
    let (handler_trait, handler_method, dispatch, output) =
        match (response_name.is_some(), is_async) {
            (true, false) => (
                quote!(RequestHandler),
                quote!(handle_request),
                quote!(__handle_typed_request),
                quote!(::std::result::Result<
                    ::std::sync::Arc<dyn #mediator::MessageName>,
                    ::std::string::String,
                >),
            ),
            (true, true) => (
                quote!(AsyncRequestHandler),
                quote!(handle_request_async),
                quote!(__handle_typed_request_async),
                quote!(#mediator::RequestFuture<'_>),
            ),
            (false, false) => (
                quote!(MessageHandler),
                quote!(handle_message),
                quote!(__handle_typed_message),
                quote!(::std::result::Result<(), ::std::string::String>),
            ),
            (false, true) => (
                quote!(AsyncMessageHandler),
                quote!(handle_message_async),
                quote!(__handle_typed_message_async),
                quote!(#mediator::DeliveryFuture<'_>),
            ),
        };
    let response_arg = response_name.map(|name| quote!(#name,));
    let call = quote! {
        #mediator::#dispatch(message, #message_name, #response_arg |message| Self::#method(self, message))
    };
    let body = if is_async {
        quote!(::std::boxed::Box::pin(#call))
    } else {
        call
    };

    quote! {
        #[#mediator::message(#message_name)]
        #visibility struct #handler {}

        impl #handler {
            #function
        }

        impl #mediator::#handler_trait for #handler {
            fn #handler_method(
                &self,
                message: ::std::sync::Arc<dyn #mediator::MessageName>,
            ) -> #output {
                #body
            }
        }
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
        let (handler, request_name) = parse_handler_message(input)?;
        input.parse::<Token![,]>()?;
        let response_name = parse_message_name(input)?;
        input.parse::<Option<Token![,]>>()?;
        Ok(Self {
            handler,
            request_name,
            response_name,
        })
    }
}

struct MessageHandlerArgs {
    handler: Ident,
    message_name: LitStr,
}

impl Parse for MessageHandlerArgs {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let (handler, message_name) = parse_handler_message(input)?;
        input.parse::<Option<Token![,]>>()?;
        Ok(Self {
            handler,
            message_name,
        })
    }
}

fn parse_handler_message(input: ParseStream<'_>) -> syn::Result<(Ident, LitStr)> {
    let handler = input.parse()?;
    input.parse::<Token![,]>()?;
    Ok((handler, parse_message_name(input)?))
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

use proc_macro::TokenStream;
use quote::quote;
use syn::parse::ParseStream;
use syn::{Ident, ItemStruct, LitStr, parse_macro_input};

/// Implement the trait MessageName for the given struct.
/// Example:
/// #[message(message_name)]
#[proc_macro_attribute]
pub fn message(args: TokenStream, input: TokenStream) -> TokenStream {
    let message_name = parse_macro_input!(args with parse_message_name);
    let input_struct = parse_macro_input!(input as ItemStruct);
    let struct_name = &input_struct.ident;

    quote! {
        #input_struct

        impl MessageName for #struct_name {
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

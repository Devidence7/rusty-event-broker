use std::any::Any;
use std::sync::Arc;

pub trait MessageName: Send + Sync + 'static + private::ArcDowncast {
    fn message_name(&self) -> &'static str;

    fn as_any(&self) -> &dyn Any;
}

impl dyn MessageName {
    pub(crate) fn downcast_arc<T: MessageName>(self: Arc<Self>) -> Option<Arc<T>> {
        let mut output: Option<Arc<T>> = None;
        private::ArcDowncast::move_arc_into(self, &mut output);
        output
    }
}

mod private {
    use std::any::Any;
    use std::sync::Arc;

    pub trait ArcDowncast {
        fn move_arc_into(self: Arc<Self>, output: &mut dyn Any);
    }

    impl<T: Any + Send + Sync + ?Sized> ArcDowncast for T {
        fn move_arc_into(self: Arc<Self>, output: &mut dyn Any) {
            if let Some(output) = output.downcast_mut::<Option<Arc<Self>>>() {
                *output = Some(self);
            }
        }
    }
}

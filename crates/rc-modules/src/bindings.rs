//! Bindings to the contract. The world with all exports is used only for generation: the host looks up
//! every interface separately, so a module may have any set of them.

wasmtime::component::bindgen!({
    path: "../../wit",
    world: "rustcart:module/everything",
    imports: {
        "rustcart:module/settings.get": async | trappable,
        "rustcart:module/settings.secret": async | trappable,
        "rustcart:module/http-client.send": async | trappable,
        "rustcart:module/kv.get": async | trappable,
        "rustcart:module/kv.set": async | trappable,
        "rustcart:module/kv.compare-and-set": async | trappable,
        "rustcart:module/kv.delete": async | trappable,
        "rustcart:module/db.query": async | trappable,
        "rustcart:module/db.execute": async | trappable,
        "rustcart:module/shipments.get": async | trappable,
        "rustcart:module/background.enqueue": async | trappable,
        "rustcart:module/background.publish": async | trappable,
        "rustcart:module/background.invalidate": async | trappable,
        default: trappable,
    },
    exports: { default: async },
    with: {
        "rustcart:module/catalog.product": crate::host::Product,
        "rustcart:module/catalog.variant-item": crate::host::VariantItem,
        "rustcart:module/orders.order": crate::host::Order,
        "rustcart:module/shipments.shipment": crate::host::Shipment,
    },
    require_store_data_send: true,
});

/// Modules in TypeScript run on QuickJS, which asks for a Node console. Its output goes to the module's log.
pub mod js {
    wasmtime::component::bindgen!({
        inline: "package jco:node@0.1.0;
            interface console {
                enum output-destination { stdout, stderr }
                write: func(destination: output-destination, value: string);
                is-terminal: func(destination: output-destination) -> bool;
                color-depth: func(destination: output-destination) -> u8;
            }
            world js { import console; }",
        imports: { default: trappable },
    });
}

pub use exports::rustcart::module as exported;
pub use rustcart::module as host;

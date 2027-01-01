# Components of the modules used by the browser tests. Built apart from the shop: they are not a part of it.
FROM rust:1.101-slim-trixie
RUN rustup target add wasm32-wasip2
WORKDIR /src
COPY rust-toolchain.toml ./
COPY wit wit
COPY sdk sdk
COPY modules modules
COPY crates/rc-modules/tests crates/rc-modules/tests
RUN sed -i '/components/d' rust-toolchain.toml && CARGO_TARGET_DIR=/target sh crates/rc-modules/tests/build.sh /wasm
RUN for m in modules/flat-rate modules/nova-post modules/faq modules/stripe modules/liqpay crates/rc-modules/tests/bank crates/rc-modules/tests/hostile; do \
      n=$(basename $m); mkdir -p /modules/$n; cp -r $m/module.toml $m/settings.schema.json $m/migrations $m/templates $m/blocks $m/locales /modules/$n/ 2>/dev/null; \
      cp /wasm/$(echo $n | tr - _).wasm /modules/$n/module.wasm; done; ls -R /modules

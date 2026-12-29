# Built from the official Penpot images of your version. Of Penpot itself only src/penpot-utils.js is stored here.
ARG PENPOT_VERSION=2.20.0
FROM penpotapp/frontend:${PENPOT_VERSION} AS frontend
FROM penpotapp/exporter:${PENPOT_VERSION} AS exporter

FROM penpotapp/mcp:${PENPOT_VERSION} AS setup
USER 0
WORKDIR /studio
COPY package.json ./
COPY scripts scripts
COPY src src
COPY --from=frontend /var/www/app/js /from/js
COPY --from=frontend /var/www/app/index.html /from/index.html
COPY --from=exporter /opt/penpot/exporter/resources/wasm /from/wasm
RUN ["node", "scripts/setup.mjs", "/from/js", "/from/index.html", "/from/wasm", "/opt/penpot/mcp", "/studio/vendor"]
RUN ["node", "scripts/warm.mjs"]

FROM penpotapp/mcp:${PENPOT_VERSION}
USER 0
WORKDIR /studio
COPY --from=setup /studio /studio
# The MCP library and its dependencies, as shipped and pinned by Penpot.
COPY --from=setup /opt/penpot/mcp/node_modules /studio/node_modules
USER 65532:65532
ENV NODE_ENV=production STUDIO_MCP_HOST=0.0.0.0 STUDIO_MCP_PORT=4410
EXPOSE 4410
HEALTHCHECK --interval=30s --timeout=5s CMD ["node", "-e", "fetch('http://127.0.0.1:'+process.env.STUDIO_MCP_PORT+'/healthz').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
ENTRYPOINT ["node", "src/server.mjs"]
CMD []

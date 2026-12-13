FROM nginxinc/nginx-unprivileged:1.29-alpine@sha256:0c79d56aee561a1d81c63f00eee5fb5fe29279560cdc55e91425133104c7fbe6
COPY --chown=101:101 index.html /usr/share/nginx/html/index.html
COPY --chown=101:101 styles.css /usr/share/nginx/html/styles.css
COPY --chown=101:101 app.js /usr/share/nginx/html/app.js
COPY --chown=101:101 favicon.svg /usr/share/nginx/html/favicon.svg

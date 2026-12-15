FROM nginxinc/nginx-unprivileged:1.29-alpine@sha256:0c79d56aee561a1d81c63f00eee5fb5fe29279560cdc55e91425133104c7fbe6
COPY --chown=101:101 --chmod=0444 default.conf /etc/nginx/conf.d/default.conf
COPY --chown=101:101 --chmod=0444 index.html /usr/share/nginx/html/index.html
COPY --chown=101:101 --chmod=0444 styles.css /usr/share/nginx/html/styles.css
COPY --chown=101:101 --chmod=0444 app.js /usr/share/nginx/html/app.js
COPY --chown=101:101 --chmod=0444 favicon.svg /usr/share/nginx/html/favicon.svg
COPY --chown=101:101 --chmod=0444 fonts/geist-latin.woff2 /usr/share/nginx/html/fonts/geist-latin.woff2
COPY --chown=101:101 --chmod=0444 fonts/geist-mono-latin.woff2 /usr/share/nginx/html/fonts/geist-mono-latin.woff2
COPY --chown=101:101 --chmod=0444 fonts/instrument-serif-regular.woff2 /usr/share/nginx/html/fonts/instrument-serif-regular.woff2
COPY --chown=101:101 --chmod=0444 fonts/instrument-serif-italic.woff2 /usr/share/nginx/html/fonts/instrument-serif-italic.woff2

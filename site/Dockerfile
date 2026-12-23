FROM nginxinc/nginx-unprivileged:1.29-alpine@sha256:0c79d56aee561a1d81c63f00eee5fb5fe29279560cdc55e91425133104c7fbe6
COPY --chown=101:101 --chmod=0444 default.conf /etc/nginx/conf.d/default.conf
COPY --chown=101:101 --chmod=0444 index.html /usr/share/nginx/html/index.html
COPY --chmod=a=rX docs/index.html /usr/share/nginx/html/docs/
COPY --chown=101:101 --chmod=0444 styles.css /usr/share/nginx/html/styles.css
COPY --chown=101:101 --chmod=0444 home.css home.js /usr/share/nginx/html/
COPY --chown=101:101 --chmod=0444 app.js /usr/share/nginx/html/app.js
COPY --chown=101:101 --chmod=0444 mine.webp /usr/share/nginx/html/mine.webp
COPY --chown=101:101 --chmod=0444 favicon.svg /usr/share/nginx/html/favicon.svg
COPY --chmod=a=rX assets /usr/share/nginx/html/assets/
COPY --chmod=a=rX fonts/*.woff2 fonts/OFL.txt /usr/share/nginx/html/fonts/

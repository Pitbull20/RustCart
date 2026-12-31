FROM postgres:18.6
COPY start.sh make-secrets.sh /usr/local/bin/
COPY init.sh /docker-entrypoint-initdb.d/10-rustcart.sh
COPY harden.sql.part /docker-entrypoint-initdb.d/
RUN chmod 755 /usr/local/bin/start.sh /usr/local/bin/make-secrets.sh /docker-entrypoint-initdb.d/10-rustcart.sh
ENTRYPOINT ["start.sh"]
CMD ["postgres"]

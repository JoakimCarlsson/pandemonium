FROM n0computer/iroh-relay:v1.7.0
COPY --chmod=755 start.sh /start.sh
STOPSIGNAL SIGINT
ENTRYPOINT ["/start.sh"]

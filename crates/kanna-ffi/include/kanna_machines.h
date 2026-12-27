#ifndef KANNA_MACHINES_H
#define KANNA_MACHINES_H

char *kanna_machines_client(const char *key_path);
char *kanna_machines_claim(const char *device);
char *kanna_machines_link(const char *request);
char *kanna_machines_port_open(const char *request);
void kanna_machines_port_close(const char *key);
char *kanna_machines_path(const char *key);
void kanna_machines_know(const char *request);
void kanna_machines_free(char *string);

#endif

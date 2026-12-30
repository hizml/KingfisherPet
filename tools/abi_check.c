#include "kf_core.h"
#include <assert.h>
#include <string.h>
#include <stdio.h>
int main(void) {
  assert(kf_version_is_newer("2.0.0","1.7.0")==1);
  KfDayFactors factors = {0};
  kf_rhythm_day_factors(12, &factors);
  assert(factors.fish == 1.0);
  kf_rhythm_day_factors(12, NULL);
  KfWxFactors weather={0};
  kf_weather_factors(0,0,0,&weather);
  assert(weather.overall > 0.0);
  KfThinkBands bands = {0};
  kf_rhythm_think_bands(0.5,12,&weather,&bands);
  assert(bands.walk_end>bands.idle_band);
  kf_rhythm_think_bands(0.5,12,NULL,&bands);
  assert(bands.widths[1]==8.0);
  double nap[2]={0};
  kf_rhythm_nap_seconds(12,nap);
  assert(nap[0]==5 && nap[1]==9);
  int32_t hot=1,cold=1;
  kf_weather_temp_flags(20.0,0,&hot,&cold);
  assert(!hot&&!cold);
  assert(kf_weather_qw_is_new_api("example.qweatherapi.com")==1);
  assert(!kf_weather_sanitized_host("https://example.com"));
  char *host=kf_weather_sanitized_host("https://devapi.qweather.com");
  assert(host && !strcmp(host,"devapi.qweather.com"));
  kf_string_free(host);
  assert(kf_lan_theme_valid("fluff")==1 && !kf_lan_theme_valid(NULL));
  char *v=kf_lan_visitor_theme("fluff","flat");
  assert(v && !strcmp(v,"fluff"));
  kf_string_free(v);
  char *mid=kf_lan_machine_hash("sample");
  assert(mid&&strlen(mid)==16);
  char *line=kf_lan_encode("HELLO","bird",mid,"demo","fluff");
  assert(line);
  KfLanMsg msg={0};
  assert(kf_lan_decode(line,&msg));
  assert(msg.theme && !strcmp(msg.theme,"fluff"));
  kf_lan_msg_free(&msg);
  assert(!msg.theme && !msg.name);
  assert(!kf_lan_decode(NULL,&msg));
  assert(!kf_lan_decode(line,NULL));
  kf_string_free(line);
  kf_string_free(mid);
  puts("13 C entry points verified, plus free and null handling");
}

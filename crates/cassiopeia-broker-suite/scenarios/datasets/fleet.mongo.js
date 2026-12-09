var docs = [];
function pad(n) {
  var digits = String(n);
  return digits.length >= 4 ? digits : ('000' + digits).slice(-4);
}
function stored(type, value, t) {
  return {type: type, value: value, creDate: t, modDate: t, mdNames: []};
}
for (var n = 1; n <= COUNT; n++) {
  var t = T(S - COUNT - 10 + n);
  var latitude = '40.4' + pad(n);
  var longitude = '-3.7' + pad(n);
  docs.push({
    _id: {id: 'v-' + pad(n), type: 'Vehicle', servicePath: '/'},
    attrNames: ['speed', 'status', 'location', 'refDevice'],
    attrs: {
      speed: stored('Number', D(n % 120), t),
      status: stored('Text', 'on', t),
      location: stored('geo:point', latitude + ', ' + longitude, t),
      refDevice: stored('Relationship', 'd-' + (n % 10), t)
    },
    creDate: t,
    modDate: t,
    location: {attrName: 'location', coords: {type: 'Point', coordinates: [parseFloat(longitude), parseFloat(latitude)]}},
    lastCorrelator: 'broker-suite'
  });
}
db.entities.insertMany(docs);

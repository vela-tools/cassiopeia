var T = NOW;
function attribute(type, value, metadata) {
  var stored = {type: type, value: value, creDate: T, modDate: T, mdNames: metadata ? Object.keys(metadata) : []};
  if (metadata) {
    stored.md = metadata;
  }
  return stored;
}
function entity(id, type, servicePath, attrs, more) {
  var stored = {_id: {id: id, type: type, servicePath: servicePath}, attrNames: Object.keys(attrs), attrs: attrs, creDate: T, modDate: T, lastCorrelator: 'broker-suite'};
  Object.keys(more || {}).forEach(function (name) { stored[name] = more[name]; });
  return stored;
}
db.entities.insertMany([
  entity('Madrid-28079004', 'AirQualityObserved', '/Madrid/Stations', {
    NO2: attribute('Number', 22, {unitCode: {type: 'Text', value: 'GQ'}, TimeInstant: {type: 'DateTime', value: D(1796205000)}}),
    location: attribute('geo:point', '40.4238, -3.7122'),
    refDevice: attribute('Relationship', 'd-17'),
    address: attribute('StructuredValue', {streetAddress: 'Plaza de España', addressLocality: 'Madrid'}),
    dateObserved: attribute('DateTime', D(1796205000))
  }, {location: {attrName: 'location', coords: {type: 'Point', coordinates: [-3.7122, 40.4238]}}}),
  entity('urn:ngsi-ld:AirQualityObserved:Madrid-28079008', 'AirQualityObserved', '/Madrid/Stations', {
    NO2: attribute('Number', 31, {unitCode: {type: 'Text', value: 'GQ'}, timestamp: {type: 'DateTime', value: D(1796205300)}}),
    location: attribute('geo:json', {type: 'Point', coordinates: [-3.6823, 40.4215]}),
    refDevice: attribute('Relationship', 'urn:ngsi-ld:Device:d-18')
  }, {location: {attrName: 'location', coords: {type: 'Point', coordinates: [-3.6823, 40.4215]}}}),
  entity('d-17', 'Device', '/Madrid/Devices', {
    name: attribute('Text', 'Sensor%20%3CA%3E'),
    batteryLevel: attribute('Number', 0.8),
    comment: attribute('None', null),
    'temperature-max': attribute('Number', 41.5)
  }),
  entity('urn:ngsi-ld:Device:d-18', 'Device', '/Madrid/Devices', {
    name: attribute('Text', 'Sensor B'),
    batteryLevel: attribute('Number', 0.6)
  }),
  entity('alert-7', 'Alert', '/', {
    dateExpires: attribute('DateTime', D(4070908800)),
    description: attribute('Text', 'Road closed')
  }, {expDate: new Date(4070908800000)})
]);

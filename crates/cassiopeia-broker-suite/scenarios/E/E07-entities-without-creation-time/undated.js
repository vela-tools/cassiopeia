db.entities.insertMany([1, 2, 3].map(function (n) {
  return {_id: {id: 'x-' + n, type: 'Vehicle', servicePath: '/'}, attrNames: ['speed'], attrs: {speed: {type: 'Number', value: 50 + n, mdNames: []}}, modDate: NOW, lastCorrelator: 'broker-suite'};
}));

// Sites that are never decrypted (PRD S5). Everything else is. An entry covers the
// host and its subdomains. This is a starting point, not a complete list.

const government = [
  "gov", "mil", "gov.uk", "police.uk", "parliament.uk", "mod.uk", "gov.scot", "gov.wales", "gov.ie", "gc.ca",
  "canada.ca", "gov.au", "govt.nz", "gov.in", "nic.in", "gov.za", "gov.sg", "gov.hk", "gov.il", "gov.br", "gov.pl",
  "gov.pt", "gov.it", "gov.gr", "gov.tr", "gov.ua", "europa.eu", "gouv.fr", "impots.gouv.fr", "service-public.fr",
  "bund.de", "elster.de", "belgium.be", "overheid.nl", "belastingdienst.nl", "digid.nl", "admin.ch", "gv.at", "gob.es",
  "agenciatributaria.es", "gob.mx", "gob.ar", "gob.cl", "go.jp", "go.kr", "skatteverket.se", "skatteetaten.no",
  "altinn.no", "borger.dk", "skat.dk", "suomi.fi", "vero.fi", "id.me",
];

const health = [
  "nhs.uk", "nhs.net", "nhs.scot", "nhs.wales", "hscni.net", "hse.ie", "patientaccess.com", "patient.info", "bupa.co.uk",
  "mychart.com", "mychart.org", "kaiserpermanente.org", "mayoclinic.org", "clevelandclinic.org", "uhc.com", "myuhc.com",
  "aetna.com", "cigna.com", "anthem.com", "humana.com", "bcbs.com", "questdiagnostics.com", "labcorp.com", "teladoc.com",
  "zocdoc.com", "betterhelp.com", "ameli.fr", "doctolib.fr", "doctolib.de", "1177.se", "helsenorge.no", "sundhed.dk",
];

const banking = [
  // United Kingdom and Ireland
  "barclays.co.uk", "barclays.com", "barclaycard.co.uk", "hsbc.co.uk", "hsbc.com", "firstdirect.com", "lloydsbank.com",
  "lloydsbank.co.uk", "halifax.co.uk", "halifax-online.co.uk", "bankofscotland.co.uk", "natwest.com", "rbs.co.uk",
  "ulsterbank.co.uk", "santander.co.uk", "nationwide.co.uk", "tsb.co.uk", "co-operativebank.co.uk", "metrobankonline.co.uk",
  "virginmoney.com", "monzo.com", "starlingbank.com", "revolut.com", "chase.co.uk", "aib.ie", "bankofireland.com",
  "nsandi.com", "hl.co.uk",
  // North America
  "chase.com", "jpmorgan.com", "bankofamerica.com", "wellsfargo.com", "citi.com", "citibank.com", "capitalone.com",
  "usbank.com", "pnc.com", "truist.com", "ally.com", "discover.com", "americanexpress.com", "schwab.com", "fidelity.com",
  "vanguard.com", "navyfederal.org", "usaa.com", "sofi.com", "chime.com", "goldmansachs.com", "marcus.com", "etrade.com",
  "robinhood.com", "rbcroyalbank.com", "rbc.com", "td.com", "scotiabank.com", "bmo.com", "cibc.com",
  // Europe, Asia-Pacific
  "deutsche-bank.de", "commerzbank.de", "sparkasse.de", "ing.de", "ing.nl", "ing.com", "dkb.de", "n26.com", "rabobank.nl",
  "abnamro.nl", "bnpparibas", "bnpparibas.com", "credit-agricole.fr", "societegenerale.fr", "bbva.es", "bbva.com",
  "santander.com", "bancosantander.es", "caixabank.es", "unicredit.it", "intesasanpaolo.com", "ubs.com", "nordea.com",
  "seb.se", "swedbank.se", "danskebank.dk", "commbank.com.au", "nab.com.au", "westpac.com.au", "anz.com", "anz.com.au",
  "dbs.com", "dbs.com.sg", "icicibank.com", "hdfcbank.com", "onlinesbi.sbi",
  // Payments and tax
  "paypal.com", "wise.com", "klarna.com", "venmo.com", "cash.app", "coinbase.com", "intuit.com",
];

export const NEVER_DECRYPT = [...government, ...health, ...banking];

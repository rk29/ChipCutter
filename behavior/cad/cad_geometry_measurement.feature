@cad @measurement
Feature: CAD Bore Diameter and Center-to-Center Measurement
  As a CNC Machinist
  I want to measure cylindrical bores and center-to-center spacing between parallel bores on an imported STEP model
  So that I can verify part dimensions and hole spacing before setting up machining operations

  Scenario: Measuring a cylindrical bore reports its generated diameter within measurement tolerance
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    When I measure a cylindrical bore with the measurement tool
    Then the reported bore diameter matches the generated diameter within measurement tolerance

  Scenario: Measuring a pair of parallel cylindrical bores reports their exact center-to-center spacing within measurement tolerance
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    When I measure the pair of parallel cylindrical bores with the measurement tool
    Then the reported center-to-center spacing matches the generated bore spacing within measurement tolerance

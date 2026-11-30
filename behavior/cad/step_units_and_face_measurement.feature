@cad @measurement
Feature: Imperial STEP Unit Conversion and Planar Face Measurement
  As a CNC Machinist
  I want imperial inch STEP models to convert accurately into canonical millimeters and the measurement tool to report exact parallel face gaps and dihedral angles
  So that I can import inch CAD parts and inspect planar feature depths and bevel angles reliably

  Scenario: Importing an imperial inch STEP model converts part bounds accurately into millimeters
    Given an imperial inch STEP model with generated part dimensions
    When I import the imperial STEP model
    Then the imported model is recognized as inch units and its converted millimeter bounds match the generated dimensions within geometric tolerance

  Scenario: Measuring two parallel planar faces reports their exact parallel gap within measurement tolerance
    Given an imported STEP model containing parallel planar faces separated by a generated gap
    When I measure the pair of parallel planar faces with the measurement tool
    Then the reported parallel gap matches the generated face separation within measurement tolerance

  Scenario: Measuring two angled planar faces reports their dihedral angle within measurement tolerance
    Given two planar faces meeting at a generated acute angle
    When I measure the pair of angled planar faces with the measurement tool
    Then the reported dihedral angle and supplementary angle match the generated angle within measurement tolerance

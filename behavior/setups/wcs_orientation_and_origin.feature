@setups @wcs
Feature: Setup Work Coordinate System Orientation and Origin
  As a CNC Machinist
  I want to anchor a setup work coordinate system to stock points with XYZ offsets and be warned if a 3D CAD feature work coordinate system mode is selected without a 3D model
  So that part coordinates align accurately on the machine and invalid work coordinate system configurations are rejected clearly

  Scenario: Anchoring a setup work coordinate system to a stock box point with an XYZ offset aligns part coordinates accurately
    Given a 3D part model placed inside raw stock with generated dimensions
    When I anchor the setup work coordinate system to a stock box point with a generated XYZ offset
    Then the resolved work coordinate system places the anchored stock point shifted by the generated offset at the origin
    And the resolved part bounds match the generated model dimensions relative to the shifted work coordinate system

  Scenario: Selecting a 3D CAD feature work coordinate system mode on a pure-2D project is rejected with a clear error
    Given a pure-2D project with no 3D CAD model
    When I configure the setup work coordinate system to reference a 3D CAD feature
    And I validate the project
    Then project validation fails with a clear work coordinate system error

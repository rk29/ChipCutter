@setups @workholding
Feature: Workholding Fixtures and Reusable Keep-Out Regions
  As a CNC Machinist
  I want workholding fixtures and fixture-role models kept separate from target part bounds and reusable keep-out regions enforced across linked operations
  So that fixtures never pollute part stock calculations and keep-out clearance rules protect workholding consistently

  Scenario: Adding workholding fixtures or a fixture-role model keeps fixtures excluded from target part bounds
    Given a 3D part model in relative-box-stock with generated dimensions
    When I add workholding fixtures and a fixture-role model extending beyond the part
    And I validate the project
    Then the resolved target part bounds match only the target part model without fixture pollution
    And project validation reports zero-errors
    And project validation recognizes the fixture-role model as workholding rather than a target part

  Scenario: Linking a reusable keep-out region excludes that area from cutting passes across linked operations
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses shared-face-pocket-region
    And a 2d-adaptive operation with a flat-endmill cutter
    And the operation uses shared-face-pocket-region
    And a positive-clearance-reusable keep-out region
    When I link the reusable keep-out region to both operations
    And I generate toolpaths for the setup
    Then cutting passes in every linked operation stay outside the keep-out region by at least the generated clearance margin

  Scenario: Configuring a keep-out region with a negative clearance margin fails project validation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a bare-reusable keep-out region
    When I configure a negative clearance margin on the keep-out region
    And I validate the project
    Then project validation reports a negative-keepout-clearance setup error

@setups @workholding
Feature: Workholding Fixtures and Reusable Keep-Out Regions
  As a CNC Machinist
  I want workholding fixtures and fixture-role models kept separate from target part bounds and reusable keep-out regions enforced across linked operations
  So that fixtures never pollute part stock calculations and keep-out clearance rules protect workholding consistently

  Scenario: Adding workholding fixtures or a fixture-role model keeps fixtures excluded from target part bounds
    Given a 3D part model placed inside raw stock with generated dimensions
    When I add workholding fixtures and a fixture-role model extending beyond the part
    And I validate the project
    Then the resolved target part bounds match only the target part model without fixture pollution
    And project validation succeeds with zero errors
    And project validation recognizes the fixture-role model as workholding rather than a target part

  Scenario: Linking a reusable keep-out region excludes that area from cutting passes across linked operations
    Given a setup with a 3D part model
    And two machining operations over the same face
    And a reusable keep-out region placed inside the machining area with a positive clearance margin
    When I link the reusable keep-out region to both operations
    And I generate toolpaths for the setup
    Then cutting passes in every linked operation stay outside the keep-out region by at least the generated clearance margin

  Scenario: Configuring a keep-out region with a negative clearance margin fails project validation
    Given a setup with a 3D part model
    And a reusable keep-out region in the setup
    When I configure a negative clearance margin on the keep-out region
    And I validate the project
    Then project validation reports a validation error
